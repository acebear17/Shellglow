<!-- SPDX-License-Identifier: GPL-3.0-only -->
# Software factory: quality

Annex to [ADR 0065](../0065-software-factory.md). A design: nothing here runs.

## The ratchet

A ratchet is a measure that may improve and may not get worse. Two kinds are used, and they are not mixed:

- **Lists** of known debt, checked by a script on every pull request. An entry may be removed, never added. They have
  no noise, so they can be required checks.
- **Measurements** with noise. They are compared inside one run, on one machine, against the base.

What a model thinks of a screen or of the structure is never a measure. It becomes a ticket, and the maintainer
decides.

### Measures

Baselines are from the [CI run on `6aac8b9`](https://github.com/acebear17/Shellglow/actions/runs/49661387893) of
2026-12-16, medians of five. "Not measured" means just that: SF-2B measures it before a limit exists.

| Measure | Method | Baseline | Target | Allowed variance | When, where | Enforced |
|---|---|---|---|---|---|---|
| Format, clippy, tests, `deny` | `ci.yml` | Green | Green | None | Every PR; Windows, Arch, Debian, Fedora | Required today |
| Architecture exceptions | `ACCEPTED` in `architecture.py` | 0 | 0 | None | Every PR | Required today (`quality`) |
| Untranslated or unsure texts, de, fr, pt-PT | `translations.py`, `i18n` | 0 of 2,294 each | 0 | None | Every PR | Required today |
| Features without a working way in | [Reachability ledger](#reachability-ledger) | Not measured. 24 open `audit:integration` tickets are the starting list | 0 exceptions | None | Every PR | SF-2B, then required |
| Journeys that pass | `tests/journeys/` | Not measured | All, twice in a row | None: a flaky journey is a defect | Linux: every PR that touches the app. Windows: nightly | Reported, then required by the maintainer |
| Controls without a name or role | Script over the accessibility tree | Not measured | 0 | None | With the journeys | SF-2B, as a list |
| Ignored tests | Count of `#[ignore` lines, each with a reason | 9 | No more | None | Every PR | SF-2B, as a list |
| Line coverage, whole | `coverage.py` | 86.46% (98,053 of 113,410) | Parts' targets in `coverage.toml` | 0.1 points whole, 0.2 for a part. Noise seen: 0.01 and 0.07 | Every PR; Ubuntu | Advisory today. Maintainer turns on `enforce` |
| … `shellglow-ui` | Same | 67.34% | As above | 0.2 points | Same | Same |
| Surviving mutants | `mutants.py` | In the Saturday reports | Fewer | Compared with the same shard only | Saturday; Ubuntu | Advisory: too slow for a PR |
| Stability | `stability.py`, 5 rounds | Nightly reports | No failure | None | Nightly; Windows, Ubuntu | Ticket through `signals` |
| Advisories | `advisories.py`, `deny` | Nightly | 0 unhandled | None | Nightly and every PR | Required today (`deny`) |

Performance, with the limits of ADR 0004 and the 5% rule that `ci-performance.sh` already applies:

| Measure | Windows | Arch | Debian | Fedora | Limit |
|---|---|---|---|---|---|
| Cold start, ms | 78.1 | 80.3 | 84.8 | 77.2 | 300 |
| Idle processor time, ms in 30 s | 62.5 | 20 | 10 | 0 | 150 |
| Memory for an idle tab, MB | 4.58 | 4.62 | 4.63 | 4.62 | 15 |
| Keystroke p99, ms | 0.07 | 0.06 | 0.07 | 0.06 | 5% |
| Worst frame in a flood, ms | 5.13 | 6.44 | 7.77 | 6.44 | 5% |
| Scroll p95, ms | 0.50 | 0.48 | 0.63 | 0.47 | 5% |
| Large inventory, ms | 1.71 | 1.27 | 1.61 | 1.27 | 5% |

These numbers are context, not stored baselines. Ranges were wide (Debian's worst frame went from 7.1 to 15.0), and
hosted machines differ, so a change is only judged against the base measured **in the same job**. The factory changes
nothing here. It adds no second performance system.

### Changing a baseline

| Change | How |
|---|---|
| A list gets shorter | In any pull request. The script then refuses the old length. |
| A list must get longer | The maintainer, in a separate pull request that names the entry, the reason, a ticket and an end date. |
| A measured limit is loosened | The maintainer, the same way, with before and after from one run. ADR 0004's limits need an ADR. |
| A target is raised | The maintainer, when the measure has held for four weeks†. |
| An exception's date passes | The check fails on that entry until it is fixed or renewed by the maintainer. |

Nothing is accepted automatically, and the guard refuses all but the first row from an agent. Lists that agents may
shorten live outside `scripts/`, next to what they describe. † marks a starting value, as in [Tasks](tasks.md).

### Keeping agents from gaming it

The [guard](tasks.md#the-guard) refuses edits to the scripts, limits, existing journeys and their driver, and flags
deleted tests and weaker assertions. The reviewer checks that a new test fails without the fix. The scripts compare
with the base branch's list, not with the one in the pull request.

## Testing the real app

### What has to be shown

A feature counts as working when a journey, starting where a person starts, passes every step that applies:

```mermaid
flowchart LR
    e[Entry: window, menu,<br/>shortcut] --> u[UI] --> l[Adapter logic] --> c[Core] --> p[Provider:<br/>SSH, files, vault]
    p --> o[Policy] --> s[Stored] --> r[Result seen<br/>on screen]
    r --> x[Error path seen]
    r --> k[Still there after<br/>kill and restart]
```

Each journey names the steps it proves. A missing step is written down as missing, and the [reachability
ledger](#reachability-ledger) shows it.

### Options

| Option | Verdict |
|---|---|
| Slint's testing backend in `crates/shellglow-ui/src/tests*` | Keep. Fast and broad, and not the real window. |
| Slint's `system-testing` or `mcp` features in the app | No. They put test code in the program, which `architecture.py` refuses. |
| **AT-SPI on Linux** | **Yes.** Drives the unmodified package. Proven for a first journey. |
| **UI Automation on Windows** | **Yes, on hosted runners.** Proven in SF-2B's first step or dropped with a reason. |
| Coordinates and image matching | No. Breaks with every theme, size and language. |
| Screenshots | As evidence for a person or a model. |
| Comparing screenshots | Only for `--screenshot` scenes, which use made-up data and the software renderer. Advisory until two weeks† show no noise. |
| Keyboard | Yes: each journey has a keyboard-only version where the feature promises one. |
| Windows Sandbox | Optional, if the maintainer turns it on. Not needed by the design. |

### Where it runs

| | Linux | Windows |
|---|---|---|
| Place | A rootless container in the factory distribution, and the same image in CI | `windows-latest`, a new machine for each run |
| Account | `qa`, made with the container | The runner's own |
| Vault, settings, lock | That account's, empty at the start | The same |
| Secret storage | A `gnome-keyring` with a made-up password, in the container | DPAPI of the runner's account |
| Window | Xvfb at 1280x800 with a small window manager; a second size and 200% scale† | The runner's session |
| Network | None. Servers listen inside the container | Loopback only |
| Agents can use it | Yes | No: scripts only, read by `signals` |

Not covered at first, and listed as such by `candidate`: Wayland, real GPUs, mixed DPI, screen readers themselves,
touch, and Windows with a joined domain.

### The vault folder and the single instance

Two decisions shape this. The vault folder belongs to the operating system account whatever `--profile` says
(ADR 0020), and an account runs one Shellglow (ADR 0057). So on the maintainer's account a test cannot be separated
from the real vault, and cannot run next to the open app.

The design does not work around either. No build flag, environment variable or second lock name is added, and
`SHELLGLOW_MEASURED_BUILD` stays what it is, a switch for measuring in CI. **The unit of isolation is the operating
system account**, made for the test and thrown away with its container or machine. This also tests the lock itself:
a journey starts a second copy and expects the first window to come forward.

It follows that the factory never starts the app on the maintainer's account. The driver refuses to run unless the
account is `qa` in a container with the marker file `/etc/shellglow-qa`, or `GITHUB_ACTIONS` is `true` on Windows.

### Synthetic servers

| Server | Source | Used for |
|---|---|---|
| OpenSSH on loopback | `tests/openssh/` | Connecting, host key change, password and key sign-in, files, forwards |
| The same behind a proxy that can stall, cut or slow | A small Python script | Interruption, reconnecting, transfer resume |
| VNC | `Xvnc` in the container | First picture, input, disconnect |
| RDP | `xrdp` in the container, to verify | Certificate question, first picture |
| Folder of made-up files | Written by the driver | Transfers, editor, names with unusual characters |

Keys and passwords are made for each run. Nothing synthetic looks like a real host: names end in `.test`.

### Parts

| Part | Content |
|---|---|
| `tests/journeys/driver/` | One small interface, `find`, `act`, `type`, `read`, `keys`, `shot`, `restart`, `kill`, with one backend for AT-SPI and one for UI Automation |
| `tests/journeys/<area>/*.py` | One journey for each file, no waiting by fixed time |
| `tests/journeys/ledger.toml` | The reachability ledger |
| `tests/journeys/Containerfile` | The QA image: Debian stable, the package under test, display, accessibility bus, keyring, servers |
| `scripts/quality/journeys.py` | Runs journeys, checks the ledger, writes `journey-result.json` |

Names of controls are translated, so journeys run in English and look up roles and names. One `words` run starts the
app in each language and checks that the main places open.

### First journeys

1. Add a host, kill, restart, find it. (Proven by the trial.)
2. Connect, accept the host key, sign in, run a command, read its output.
3. Refuse a changed host key.
4. Create a vault, save a password, lock, unlock, use it. Wrong password.
5. Send and fetch a file; cut the connection half way; resume.
6. Open a remote file in the editor, save it, check the bytes on the server.
7. Start a second copy.
8. A policy that forbids a feature: the way in is gone or says why.
9. Open a VNC desktop, type into it, close it.
10. Every place in the main window by keyboard only.

### Reachability ledger

Most open problems are features that work in core and that nobody can reach. The ledger makes that countable:

An example:

```toml
[[feature]]
id = "files.resume-transfer"
area = "transfer"
entry = "Files tab, Transfers, Resume"
platforms = ["linux", "windows"]
journey = "transfer/resume.py"

[[feature]]
id = "editor.open-remote"
area = "editor"
entry = ""
platforms = ["linux", "windows"]
exception = { issue = 134, until = "2027-03-31" }
```

`journeys.py` fails when a journey named here does not exist, an exception has no open ticket or is past its date, or
there are more exceptions than on the base.

A list written by hand forgets things, so a second script, `scripts/quality/reach.py`, names candidates: public
functions of core that no shipped front end calls, callbacks in `api.slint` that nothing handles or triggers, and
policy keys that nothing reads. Each candidate must be in the ledger or in its list of reasons. How well this works
on the real sources is **to verify** in SF-2B; if it names too much, it stays a report for `inspect`.

### Changes to the app

None are needed to begin. If a control cannot be found because it has no accessible name, that is an accessibility
defect, and fixing it helps people too. No identifier is added only for tests.

### Cost of a run

The trial took 8.6 seconds for its first journey with the image built, and the app used 62 to 65 MB. SF-2B measures
the full set. The limit for journeys on a pull request is 10 minutes†, and what does not fit moves to the night.
