<!-- SPDX-License-Identifier: GPL-3.0-only -->
# Software factory: tasks

Annex to [ADR 0065](../0065-software-factory.md). A design: nothing here runs. Words are explained in
[Architecture](architecture.md#words).

Every number marked † is a starting limit chosen by judgement, not measured. Stage A measures it, and the
maintainer changes it in `factory/policy.json`.

## What each requested area became

| Area | Where it went | Why |
|---|---|---|
| A Exploratory production QA | `inspect`, charter `journeys` | |
| B Visual and UX | `inspect`, charter `visual` | Same app, same evidence, same filing rules |
| C Regression prevention | `implement` and `review` | Every fix brings a test that failed before it |
| D Approved issues | `implement` | |
| E Independent review | `review`, then `rework` | Never merged with the author's task |
| F Architecture and maintainability | `inspect`, charter `structure`; lists shrunk by `ratchet` | `architecture.py` already refuses breaches |
| G Performance and resources | Existing CI, read by `signals` | Scripts measure better than a model |
| H Test quality | Existing mutation and coverage runs, read by `signals`; gaps closed by `ratchet` | |
| I Documentation and localization | `inspect`, charter `words` | `i18n` already refuses a missing translation |
| J Accessibility | `inspect`, charter `access` | Names, roles and contrast are checked by script first |
| K Dependencies | Dependabot security updates, `deny`, nightly advisories, read by `signals` | No agent changes a dependency: that needs an ADR |
| L Defensive security | `inspect`, charter `security`, started by hand only | Findings stay private |
| M Release candidates | `candidate` | Deterministic, started by hand |

Nine tasks: six use a model, three do not.

## Rules shared by every task

These fill the fields that are the same everywhere. A task's table lists only what differs.

| Field | Shared value |
|---|---|
| **Trigger** | `dispatch` only, or `t3 workflow start` by the maintainer. No task starts because of a stranger's text. |
| **Services** | T3 Code, the forge and, through it, GitHub. |
| **Permissions** | Linux user `factory`. No GitHub credential, no `sudo` but the forge. Tools that start agents, threads, schedules or merges are denied. |
| **Workspace isolation** | A T3 worktree from `origin/main` for each agent step, and its own `CARGO_TARGET_DIR`, home folder, synthetic data and container. |
| **Resource budget** | One place in `factory-agents` (3). A task that compiles also holds `factory-build` (1), with 8 compiler jobs† and 24 GB† of memory through a cgroup. |
| **Deduplication** | The run key. A key that exists starts nothing. |
| **Failure** | `agent.try` returns the failure as data. The run ends as `stopped` with the reason and gives its places back. |
| **Retry** | T3 repeats an attempt that died once. The factory does not repeat a timeout, a refusal or a wrong result by itself. |
| **Escalation** | `factory:needs-human` on the ticket or pull request with one comment that says what is needed. Without a ticket, a T3 question. |
| **Evidence** | The T3 run, its thread and its typed result. Files under `/factory/work/evidence/<run>` for 14 days†. Screenshots never leave the distribution. |
| **Cancellation** | `t3 workflow cancel`. `onEnd` removes only what the run recorded as its own. |
| **No work** | `skip`, which run lists leave out. |

## The tasks

### `dispatch`

| Field | Value |
|---|---|
| Purpose | The only clock. Decides what may start. |
| Trigger, frequency | `every("15 minutes")`. Most ticks find nothing and cost a few API reads. Faster gains little when the maintainer's approval takes hours; slower makes a correction round drag. |
| Inputs | Switches and counters in the store, `policy.json`, the forge's `snapshot`. |
| Outputs | At most one new run for each task in a tick. |
| Reads / writes | Reads GitHub through the forge. Writes the store; `claim` and `release` for abandoned claims. |
| Agent, reasoning effort | None. |
| Maximum time, budget | 5 minutes. No agent place. `concurrency: 1`. |
| Eligibility | `factory/enabled` is true, no `halt`, stage allows the task, the task is enabled. |
| Deduplication | Child runs have the keys below. |
| Success | The state was read and every eligible run started, or there was none. |
| Failure, escalation | Third failed tick in a row sets `halt`. |
| Human approval | None: it starts only what is already allowed. |
| Next tasks | Any of the others. |

### `signals`

| Field | Value |
|---|---|
| Purpose | Turns a failure of the nightly or Saturday run, or of a main build, into one ticket. |
| Trigger, frequency | Once after each finished `scheduled.yml` run. It reads results that change only then. |
| Inputs | Conclusions and job names. Logs are data and are cut to the failing step. |
| Outputs | One ticket for each fingerprint, or a comment when an existing ticket's job fails again after a fix. |
| Reads / writes | Reads Actions. Writes issues with `needs-confirmation`. |
| Agent, reasoning effort | None. |
| Maximum time | 10 minutes. |
| Eligibility | The job failed in **two** runs in a row, or failed once in a job with no randomness (advisories, sizes, packages). |
| Deduplication | Key `signals/<run id>`; fingerprint `ci/<workflow>/<job>/<step>`. |
| Success | Every repeated failure has exactly one open ticket. |
| Human approval | The ticket is work only after `factory:ready`. |
| Next tasks | `explore`. An advisory follows the dependency rules and not `implement`. |
| No work | The run was green. |

### `inspect`

| Field | Value |
|---|---|
| Purpose | Looks for one kind of problem in the real app or the code. |
| Frequency | At most one a day†, and only if `main` changed in the charter's paths since it last ran. More would find the same things again. |
| Charters | `journeys`, `visual`, `access`, `words`, `structure` take turns. `security` runs by hand only. |
| Inputs | The charter, the release build of one commit, the [reachability ledger](quality.md#reachability-ledger), titles of open and recently refused tickets. |
| Outputs | Between 0 and 3 findings†, as [`finding.json`](implementation.md#contracts). |
| Reads / writes | Reads sources and the app in a QA container. Writes tickets with `needs-confirmation`. |
| Agent, reasoning effort | Claude Sonnet 5.5, medium. `structure` and `security`: Claude Opus 5.5, high. Looking is broad and cheap; judging code is not. |
| Maximum time, budget | 45 minutes†. Uses a build already made for that commit; otherwise holds the build place first. |
| Eligibility | Fewer than 10† open tickets with `needs-confirmation`. A longer list means that the maintainer is behind, not that more is needed. |
| Deduplication | Key `inspect/<charter>/<commit>`; a fingerprint for each finding; the forge refuses a known one. |
| Success | The charter's places were looked at and listed. **No finding is a success.** |
| Failure | The app does not start: one ticket, and the charter pauses until it is closed. |
| Human approval | `factory:ready`. |
| Next tasks | `explore` for each finding. |
| Evidence | Steps, accessibility tree, commit, and screenshots kept inside. |
| No work | No change in the paths, or the list is full. |

### `explore`

| Field | Value |
|---|---|
| Purpose | Finds out whether a ticket is real, and writes the smallest way to show it. |
| Frequency | At most 3 a day†, oldest highest priority first. Confirmation should be ahead of implementation, but not far. |
| Inputs | One ticket: title, body, and comments by the maintainer or the factory only. |
| Outputs | `confirmed`, `not-reproduced`, `duplicate` (with its number), `not-a-problem` or `needs-human`, with steps and a cause when found. |
| Reads / writes | Reads sources, the app and the ticket. Writes one comment and `confirmed`, or `factory:needs-human`. |
| Agent, reasoning effort | Claude Opus 5.5, medium. |
| Maximum time, budget | 60 minutes†. Builds tests when needed, with the build place. |
| Eligibility | `needs-confirmation`, and the author is the maintainer or the factory. A stranger's ticket is eligible only when the maintainer adds the label. |
| Deduplication | Key `explore/<issue>/<hash of title and body>`. |
| Success | The reproduction was repeated by script in a clean container twice, or the verdict has a reason. |
| Failure | No verdict in time: `factory:needs-human`. |
| Human approval | Closing a ticket as a false positive stays with the maintainer. |
| Next tasks | None. The maintainer decides. |
| No work | No eligible ticket. |

### `implement`

| Field | Value |
|---|---|
| Purpose | Fixes one approved ticket. |
| Frequency | At most 1 a day† in stage D and 2 a day† in stage E. The limit is the maintainer's review, not the agent. |
| Inputs | The ticket as it was when approved, the reproduction, `AGENTS.md`, the ADRs of the area. |
| Outputs | Commits on `factory/<issue>-<slug>` and [`change.json`](implementation.md#contracts). |
| Reads / writes | Reads the sources. Writes its worktree. The forge publishes the pull request. |
| Agent, reasoning effort | Claude Opus 5.5, high. Every fifth ticket† goes to Codex so that both directions of review are exercised. |
| Maximum time, budget | 3 hours†, with the build place. |
| Eligibility | All of [these](#when-a-ticket-can-be-worked-on), and fewer than 3 open factory pull requests. |
| Deduplication | Key `implement/<issue>/<attempt>`, at most 2 attempts for a ticket. |
| Success | A test fails on `main` and passes on the branch; format, clippy and the affected crates' tests pass; the [guard](#the-guard) accepts the diff. |
| Failure | The claim is released, with a comment saying what was learnt. |
| Escalation | After the second attempt, or at once when the fix needs an ADR, a dependency, a setting in the policy schema or a guarded path. |
| Human approval | Before: `factory:ready`. After: review and merge. |
| Next tasks | `review`. |
| No work | No ready ticket, or three pull requests wait. |

### `review`

| Field | Value |
|---|---|
| Purpose | Judges a factory pull request without knowing how it was made. |
| Frequency | Once for each head commit whose required checks are green. |
| Inputs | Ticket, diff, sources, check results. **Not** the author's thread, summary or reasoning. |
| Outputs | [`verdict.json`](implementation.md#contracts): `pass`, `changes` or `escalate`, with findings tied to lines. |
| Reads / writes | Reads the branch. Writes one review of type *comment*. It never approves: an approval is the maintainer's. |
| Agent, reasoning effort | The other provider than the author's: Codex `gpt-6.3-astra`, high, for Claude's work, and Claude Opus 5.5, high, for Codex's. |
| Workspace isolation | Its own worktree and target. Anything it changes there is thrown away. |
| Maximum time, budget | 45 minutes†. Holds the build place when it runs the regression test against the old code. |
| Eligibility | A `factory/*` branch, checks green, this commit not reviewed. Other pull requests only when the maintainer starts it by hand. |
| Deduplication | Key `review/<pr>/<head commit>`. |
| Success | A verdict. It confirms that the new test fails without the fix. |
| Failure | No verdict: the maintainer is told that the pull request has **no** independent review. |
| Human approval | The merge. |
| Next tasks | `rework` on `changes`; nothing on `pass`. |
| No work | No new green commit. |

If the other provider is unavailable, the review waits. The author's provider never takes its place.

### `rework`

| Field | Value |
|---|---|
| Purpose | Answers one review, failed checks or the maintainer's requested changes. |
| Frequency | At most **2 for a pull request**, whatever the cause. |
| Inputs | Branch, findings, failing steps' logs. |
| Outputs | New commits, never a rewritten history; an answer for each finding: fixed, or disagreed with a reason. |
| Reads / writes | As `implement`. |
| Agent, reasoning effort | The author's provider and model, high, in a fresh thread. |
| Maximum time, budget | 90 minutes†, with the build place. |
| Eligibility | A `changes` verdict, or red checks that are also green on `main`. |
| Deduplication | Key `rework/<pr>/<1 or 2>`. |
| Success | Checks green, then a new `review`. |
| Failure, escalation | After the second round, or when author and reviewer still disagree: `factory:needs-human`. |
| Human approval | The merge. A third round only when the maintainer starts it. |
| Next tasks | `review`. |
| No work | No findings and green checks. |

### `ratchet`

| Field | Value |
|---|---|
| Purpose | Makes one list of known debt shorter: see [Quality](quality.md#the-ratchet). |
| Frequency | At most 2 a week† and only in stage E. It is the least urgent work and gives way to everything else. |
| Inputs | One entry of one list, named by a script. |
| Outputs | A pull request that removes the entry and fixes what it excused. |
| Agent, reasoning effort | Codex `gpt-6.3-astra`, medium. Claude reviews it. |
| Reads / writes, budget | As `implement`, 2 hours†. |
| Eligibility | The maintainer allowed the list, no ready ticket waits, and fewer than 2† factory pull requests are open. |
| Deduplication | Key `ratchet/<list>/<entry>/<attempt>`; one open pull request for each list. |
| Success | The list is shorter, and no other list or limit moved the wrong way. |
| Failure | The entry rests for 30 days†. |
| Escalation | An entry that fails twice becomes a ticket. |
| Human approval | Allowing the list, and the merge. |
| Next tasks | `review`. |
| No work | Every list is empty or resting. |

### `candidate`

| Field | Value |
|---|---|
| Purpose | Gathers the proof for a release candidate. It releases nothing. |
| Trigger, frequency | The maintainer, before a release. |
| Inputs | A commit on `main`. |
| Outputs | One T3 result: each check with pass, fail or **not covered**. |
| Reads / writes | Reads the runs the maintainer started: the trial run of `release.yml`, `packages.yml` and `scheduled.yml`. Runs the Linux journeys on the packages. Writes nothing to GitHub. |
| Agent, reasoning effort | None. |
| Maximum time, budget | 2 hours. One QA container at a time. |
| Eligibility | The three runs belong to that commit. Otherwise it says which is missing and how to start it. |
| Deduplication | Key `candidate/<commit>/<n>`. |
| Success | Every line has a result. |
| Failure | A failed line is shown as such. It opens no ticket by itself. |
| Human approval | The tag and the release stay entirely with the maintainer. |
| Next tasks | None. |

## The guard

A script that reads only the diff. It runs twice: after the agent, and again inside the forge before anything is
published.

It **refuses** a change to:

- `.github/`, `scripts/`, `factory/`, `docs/adr/`, `AGENTS.md`, `CLAUDE.md` or a tool's configuration;
- `deny.toml`, `clippy.toml`, `rust-toolchain.toml`, lint levels, `Cargo.toml` dependencies, or `Cargo.lock` beyond
  what the workspace's own crates need;
- `SECURITY.md`, `PRIVACY.md`, `LICENSE`, `docs/privacy/`, `packaging/`, the update key;
- `crates/shellglow-osbind/` and the vault in core;
- a performance limit, a coverage target, or a ratchet list that becomes longer;
- an existing journey or the journey driver under `tests/journeys/`. New journeys are welcome;
- more than 15 files or 600 changed lines† without generated files and translations.

It **flags for the maintainer**, in the pull request itself: a deleted or renamed test, fewer assertions in a changed
test, and a new `#[ignore]`, `#[allow]`, sleep or retry.

A refused path is not a failure of the design. It means that a person makes that change.

## Issue lifecycle

Labels are reused. Five are new, created by the maintainer in SF-2A: `needs-confirmation`, `confirmed`,
`factory:ready`, `factory:working`, `factory:needs-human`.

```mermaid
stateDiagram-v2
    [*] --> Awaiting: found, or labelled by the maintainer
    Awaiting --> Confirmed: explore reproduced it
    Awaiting --> Closed: false positive or duplicate (maintainer)
    Confirmed --> Ready: maintainer adds factory:ready
    Ready --> Awaiting: text edited after approval
    Ready --> Working: claimed
    Working --> Ready: attempt failed, one left
    Working --> NeedsHuman: second failure or out of scope
    Working --> Open: pull request published
    Open --> Open: at most two corrections
    Open --> NeedsHuman: third would be needed
    Open --> Resolved: maintainer merges
    Resolved --> Awaiting: reproduced again after the fix
    NeedsHuman --> Ready: maintainer decides
```

| State | How it is seen on GitHub |
|---|---|
| Newly discovered, awaiting confirmation | `needs-confirmation` |
| Confirmed | `confirmed` |
| Ready | `factory:ready`, added by the maintainer |
| In progress | `factory:working`, with a claim comment |
| Blocked | GitHub's own *blocked by*, or `factory:needs-human` |
| PR open, awaiting review | A linked open pull request and its checks and reviews |
| Resolved | Closed by the merge |
| Reopened | Open again, with `needs-confirmation` |

### When a ticket can be worked on

All of these hold:

1. it is open and has `factory:ready`, and GitHub's timeline says that **the maintainer** added it;
2. neither title nor body changed after that;
3. it has a priority label, and no `question`, `wontfix`, `duplicate` or `factory:needs-human`;
4. it has no assignee, no open blocker and no open linked pull request;
5. no branch other than the factory's names it;
6. the area is allowed in `policy.json`. At first, Windows-only code, the vault, the update path and `osbind` are not;
7. it has been attempted less than twice.

Order: `priority:P0` to `P4`, then the oldest. A ticket that unblocks others goes first within its priority.

### Rules

- **Owner approval.** `confirmed` states a fact. `factory:ready` states a decision. Only the second leads to code.
- **People first.** Assigning a ticket, linking a pull request or pushing a branch that names it takes it away from
  the factory at the next tick. A run that is working stops before publishing.
- **Duplicates.** Each factory ticket ends with a hidden marker, `<!-- factory:v1 fp=<area>/<check>/<symptom> -->`. The
  forge refuses a marker that is open or was closed as *not planned*. The agent also names the closest existing
  ticket and says why it is not the same.
- **Claims.** The store holds the claim, in the same transaction that starts the run. Label and comment show it.
- **Abandoned claims.** A claim whose run has ended without a pull request is released at the next tick. A claim on
  GitHub without one in the store, after a reinstall for example, is released after 24 hours†, unless a
  `factory/*` branch exists: then a person is asked.
- **False positives.** The maintainer closes as *not planned*. The marker then keeps it from coming back. Three false
  positives in a row from one charter† switch that charter off.
- **Verification and reopening.** After the merge, the ticket's reproduction runs once against `main`. If it still
  fails, or fails later in `inspect`, the forge reopens the ticket. It does not file a new one.

## Pull request lifecycle

```mermaid
sequenceDiagram
    participant D as dispatch
    participant I as implement
    participant F as forge
    participant G as GitHub checks
    participant R as review (other provider)
    participant O as Maintainer
    D->>F: claim the ticket
    D->>I: start, key implement/issue/attempt
    I->>I: failing test, fix, checks, guard
    I->>F: publish a bundle
    F->>F: guard again, limits
    F->>G: push factory/* and open a draft
    G-->>D: green (seen at a tick)
    D->>R: start, key review/pr/commit
    R->>F: verdict as a comment
    alt changes, fewer than two corrections
        D->>I: rework in a fresh thread
    else pass
        F->>O: draft becomes ready for review
        O->>G: reviews, approves and merges
    else two corrections used, or disagreement
        F->>O: factory:needs-human
    end
```

- A pull request stays a draft until checks and the independent review pass, so the maintainer is asked once.
- Its body says: ticket, what changed, the test that failed before, both providers and models, corrections used,
  flags from the guard, and what was not checked.
- A conflict with `main` is resolved by merging `main` into the branch, and counts as a correction. Nothing is
  force-pushed.
- A pull request without an answer from the maintainer stays. After 14 days† it gets no reminder; it only keeps
  its place among the three.

## Concurrency

| Limit | Mechanism |
|---|---|
| Three agents in total | `within("factory-agents", { limit: 3 }, …)` around **every** agent step, and denied agent-starting tools |
| One compiler | `within("factory-build", { limit: 1 }, …)`, always taken before the agent place |
| One run for one thing | The run key, the claim transaction, and the forge refusing a second pull request for a ticket |
| No loop | Only `dispatch` starts runs. No task starts itself. Counters for attempts and corrections never go down. |
| Three open pull requests | Checked by `dispatch` and again by the forge |
| One pull request in crowded files | `.po` and `.pot`, `app.slint`, `api.slint`, `tests.rs`, `Cargo.lock`, `policy/schema.toml` and what is generated from it |

Two details of T3 decide how this is written:

- A run never uses `invoke` while it holds a place, because the child could wait for that place for ever.
- A paused or cancelled run gives its place back while its agent may still be stopping. Agents therefore run through
  `agent.try`. If T3 reports that a turn could not be stopped, the run sets `halt` and nothing more starts.

The maintainer's own sessions on Windows are not counted: the factory cannot see them. The processor and memory
limits of the distribution keep it from slowing them much.

### Names

| Thing | Name |
|---|---|
| Branch | `factory/<issue>-<slug>`, `factory/ratchet-<list>-<entry>` |
| Worktree | T3's own, recorded in the run |
| Target, home and data | `/factory/work/{target,home,data}/<run id>` |
| Container | `sgf-<run id>` |
| Evidence | `/factory/work/evidence/<run id>` |
| Commit author | The App's bot name, with its own sign-off line |

### Seeing the maintainer's work

Before a claim and again before publishing, the forge compares the paths of the change with open pull requests and
with branches pushed in the last 14 days†. An overlap makes the ticket wait. Work that was never pushed is invisible
to the factory, so a branch pushed early, or an assignment, is how the maintainer keeps an area to themselves.

### Cleaning up

A run writes what it creates to its own list **before** creating it. At the end it removes exactly those things:

- the target, data and container always;
- the worktree only when it is clean and its commits are published, or the run failed before its first commit;
- otherwise the worktree stays, and its path is in the escalation.

Nothing that is not on a list is removed, and the factory never looks for things to delete on Windows.
