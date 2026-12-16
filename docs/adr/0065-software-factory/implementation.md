<!-- SPDX-License-Identifier: GPL-3.0-only -->
# Software factory: implementation

Annex to [ADR 0065](../0065-software-factory.md). A design: nothing here runs. † marks a starting value, as in
[Tasks](tasks.md).

Work starts when ADR 0065 is accepted. SF-2 writes files in the repository with every trigger off. SF-3 tries them.

## Order

```mermaid
flowchart LR
    a[SF-1<br/>ADR 0065 accepted] --> k[SF-2.0<br/>contracts]
    k --> A[SF-2A<br/>orchestration, forge]
    k --> B[SF-2B<br/>journeys, ledger]
    k --> C[SF-2C<br/>briefs, guard, review]
    A --> j[Integration<br/>owned by SF-2A]
    B --> j
    C --> j
    j --> t[SF-3<br/>trial] --> s[Stage A, by the maintainer]
```

Merge order: **SF-2.0, then SF-2B, SF-2C and SF-2A**. After the contracts, the three can be written at the same time,
because no file has two owners and each tests against the contracts' examples. SF-2A merges last and joins them.

| | Branch | Workspace | Depends on |
|---|---|---|---|
| SF-2.0 | `infrastructure/sf-2-contracts` | Any | ADR 0065 |
| SF-2A | `infrastructure/sf-2a-orchestration` | `Shellglow-SF2A-Orchestration` | SF-2.0 |
| SF-2B | `infrastructure/sf-2b-journeys` | `Shellglow-SF2B-Journeys` | SF-2.0 |
| SF-2C | `infrastructure/sf-2c-agents` | `Shellglow-SF2C-Agents` | SF-2.0 |
| SF-3 | `infrastructure/sf-3-trial` | `Shellglow-SF3-Trial` | All |

Each worktree sits beside the main checkout and has its own Cargo target. Each of the four pull requests is reviewed
by the maintainer alone, can be reverted alone, and leaves `main` working.

## File ownership

| Path | Owner | Content |
|---|---|---|
| `factory/contracts/` | SF-2.0, then frozen: a change needs all three owners | JSON Schemas and examples |
| `factory/policy.json` | SF-2.0, values by SF-2A | Stage, limits, models, areas, paths |
| `factory/README.md` | SF-2A | What it is, how it is installed, how it is stopped |
| `factory/workflows/*.ts`, `factory/workflows/lib/` | SF-2A | Dispatcher and tasks |
| `factory/forge/` | SF-2A | The forge and its tests |
| `factory/install/` | SF-2A | Distribution set-up, install, self-test, removal |
| `.github/CODEOWNERS` | SF-2A | The maintainer, for everything |
| `scripts/ci-changes.sh`, `scripts/test-ci-changes.sh` | SF-2.0 | `factory/*` builds nothing |
| `docs/dev/factory.md` | SF-2A | Handbook for the maintainer, once it is real |
| `tests/journeys/` | SF-2B | Driver, journeys, ledger, image |
| `scripts/quality/journeys.py`, `reach.py` and their tests | SF-2B | Checks |
| `.github/workflows/journeys.yml` | SF-2B | Linux and Windows journeys |
| `scripts/quality/lint.sh`, the `quality` job | SF-2B | One line for each new check |
| `factory/briefs/` | SF-2C | Briefs and charters |
| `factory/guard/` | SF-2C | The guard and its tests |
| `factory/agents/` | SF-2C | Managed settings for Claude Code and Codex, the list of allowed tools |
| `factory/evals/` | SF-2C | Seeded changes for judging the reviewer |

Nobody changes `crates/`. A missing accessible name found by SF-2B becomes a ticket.

Python uses only the standard library, as in `scripts/quality/`. Workflow files import nothing but Node's own
modules. Every file starts with the licence line.

## Contracts

SF-2.0 writes them as JSON Schema, each with one valid and one invalid example. The workflows use matching Effect
schemas, and a test runs both against the same examples so they cannot drift apart. Shown here in short form:

```ts
type Finding = {                       // finding.json: inspect and signals -> forge
  v: 1
  area: string                         // an area in policy.json
  check: string                        // journey, charter or CI job
  symptom: string                      // a-z, 0-9 and "-", at most 60 characters
  title: string                        // at most 90 characters
  category: "bug" | "accessibility" | "ui" | "localisation" | "documentation"
          | "performance" | "technical-debt" | "integration" | "security"
  priority: "P1" | "P2" | "P3" | "P4"  // a proposal; P0 is set by people
  commit: string
  steps: string[]
  expected: string
  actual: string
  closest: { issue: number; why_different: string } | null
}

type Change = {                        // change.json: implement, rework, ratchet -> guard, forge
  v: 1
  ticket: number | null                // null only for ratchet
  branch: string
  base: string
  head: string
  title: string                        // a Conventional Commit
  summary: string
  test: { name: string; fails_on_base: boolean; passes_on_head: boolean }
  checks: { name: string; passed: boolean }[]
  answers: { finding: string; result: "fixed" | "disagree"; why: string }[]
  not_checked: string[]
  blocked: null | { why: "adr" | "dependency" | "policy-schema" | "guarded-path" | "unclear"; detail: string }
}

type Verdict = {                       // verdict.json: review -> dispatcher, forge
  v: 1
  pr: number
  head: string
  verdict: "pass" | "changes" | "escalate"
  findings: { id: string; severity: "must" | "should"; file: string; line: number; problem: string; evidence: string }[]
  test_fails_without_fix: boolean | null
  not_checked: string[]
}

type JourneyResult = {                 // journey-result.json: journeys.py -> signals, candidate, inspect
  v: 1
  commit: string
  platform: "linux" | "windows"
  journeys: { id: string; result: "pass" | "fail" | "not-run"; failed_step: string | null; seconds: number }[]
  ledger: { features: number; exceptions: number }
}

type Claim = { issue: number; run: string; attempt: 1 | 2; branch: string; at: string }
```

`changes` needs at least one `must`. A `should` is shown to the maintainer and never starts a correction.

### Forge verbs

Called as `sudo -n -u factory-forge /opt/factory/forge <verb>`, with JSON on standard input and JSON on standard
output. Exit 0: done, or already done. Exit 2: refused, with a reason. Exit 3: try later. Each write takes a `key`,
and the same key has an effect once.

| Verb | From stage | Does | Refuses |
|---|---|---|---|
| `snapshot` | A | Open issues, labels with who added them, blockers, pull requests with checks and head, recent branches | |
| `read-issue` | A | Title, body, trusted comments, approval state | A ticket that is not eligible for the caller's task |
| `ci-results` | A | Finished runs of named workflows, failing steps | Other workflows |
| `create-issue` | B | A ticket from `Finding` | `security`, a known marker, more than 3† a day, more than 10† unconfirmed |
| `comment` | B | One comment on a factory or claimed ticket | More than 20† a day, mentions of people |
| `label` | B | Adds or removes `needs-confirmation`, `confirmed`, `factory:working`, `factory:needs-human` | **`factory:ready`**, every other label |
| `reopen-issue` | B | A factory ticket whose reproduction fails again | Tickets closed as not planned |
| `claim`, `release` | D | Label and comment for a claim | Missing or void approval, an assignee, a linked pull request |
| `post-verdict` | C | A review of type comment | A commit that is not the head |
| `publish` | D | Checks a Git bundle with the guard, pushes `factory/*`, opens or updates a draft | A path the guard refuses, a rewritten history, a fourth open pull request, a second one for a ticket |
| `mark-ready` | D | Draft becomes ready for review | No `pass` verdict for the head, or red checks |

There is no other verb. `merge`, `approve`, `close`, `delete`, `release` and `settings` do not exist, and a test
checks the list.

### Store keys

| Key | Value | Missing means |
|---|---|---|
| `factory/enabled`, `task/<name>/enabled` | boolean | `false` |
| `provider/<id>/enabled` | boolean | `true` |
| `factory/dry-run` | boolean | `true` |
| `factory/halt` | `{ reason, at }` | Not halted |
| `claim/<issue>` | `Claim` | Free |
| `attempts/<issue>`, `corrections/<pr>` | number | Counted from GitHub |
| `count/<date>/<task>` | number | 0, or the maximum after a lost store |
| `provider/<id>/rest-until` | time | None |
| `charter/<name>` | `{ commit, at, false_positives, enabled }` | Never ran |

The stage is in `/etc/factory/policy.json` only. The store can make the factory do less than the stage allows, never
more.

### Workflow shape

How a step that compiles is written, so that all tasks take places in the same order. An illustration, not a file:

```ts
const result = yield* within("factory-build", { limit: 1 },
  within("factory-agents", { limit: 3 },
    agent.try("implement", {
      project, brief, returns: Change, model: policy.model, runtimeMode: "auto",
      workspace: { type: "worktree", baseRef: "origin/main", startFromOrigin: true },
      timeout: "3 hours",
    })))
```

## SF-2.0: contracts

**Scope.** `factory/contracts/`, `factory/policy.json` with stage `A` and everything disabled, and the new folder in
`ci-changes.sh`.

**Accepted when** every example is judged as intended by a test that runs in the `quality` job, and no file is in a
place where T3, Claude Code, Codex or GitHub runs it.

## SF-2A: orchestration

**Scope.** The distribution, the forge, the workflows, the installer and the handbook. With stand-ins for briefs,
guard and journeys until SF-2B and SF-2C are merged.

**Steps**

1. Prove what is marked *to verify* for T3 and WSL: `t3 serve` without systemd, pairing, `auto` mode with Cargo and
   rootless containers, cgroup limits, the output tool with the others denied.
2. `factory/install/`: one script that makes the distribution and shows each step, one that installs a given commit of
   `main` after showing the difference, one self-test, one removal. They run only when the maintainer starts them.
   The workflows land in T3's folder with Labs off and `factory/enabled` missing.
3. The forge with a fake GitHub for tests, then against a throwaway repository.
4. `dispatch` and `signals`, then the other tasks.
5. Prove the two rulesets on the throwaway repository and write down exactly what the maintainer clicks.

**Accepted when**

- With ten eligible tickets and stand-in agents, there are never more than three agents or one build, also across a
  restart in the middle, a cancelled run and a paused run.
- Two dispatchers started together give one run and one claim.
- Every refusal in the verb table has a test, and so do a repeated key and a crash between push and pull request.
- The App's token fails to merge, to approve a pull request for the maintainer, to edit a workflow and to change a
  setting, each tried on the throwaway repository.
- `factory` cannot read the App key. From inside, no Windows drive and no Windows program can be reached.
- A label added by someone else, and an edit after the label, both make a ticket ineligible.
- After installing and removing, the repository, the maintainer's Windows T3 and their Claude Code and Codex
  settings are unchanged.
- A tick without work starts no agent. Its time and the server's idle memory are written in the handbook.

**Tests.** Python unit tests for the forge, Node's test runner for pure functions in `lib/`, the self-test inside the
distribution. No Rust build.

**Integration.** Replaces the stand-ins, runs one dry-run of each task and fixes what does not fit.

## SF-2B: journeys

**Scope.** Everything in [Testing the real app](quality.md#testing-the-real-app) and the lists that need a new script.

**Steps**

1. First, one small proof: UI Automation finds and presses *New host* in the release build on `windows-latest`. If it
   cannot, Windows journeys are left out, the reason goes into this annex, and the rest goes on.
2. Image, driver and the first three journeys on Linux.
3. `journeys.yml`: Linux on pull requests that touch the app, not required; Windows at night and by hand. It uses
   no new cache.
4. The ledger, filled from the open `audit:integration` tickets, and `journeys.py`.
5. The other first journeys, names and roles, `reach.py`.

**Accepted when**

- The first ten journeys pass 20 times in a row on Linux, or each that does not has a ticket.
- Breaking a feature on purpose, by removing a callback, makes its journey fail and name the step.
- The driver refuses to start the app under an account that is not disposable, with a test.
- No file under `crates/` changed and `architecture.py` still passes.
- A removed ledger entry, a longer exception list and an outdated exception are each refused by a test.
- The time for a pull request and the memory used are measured and written down.

**Tests.** `test_quality.py` style tests for the scripts; the journeys themselves.

## SF-2C: agents and review

**Scope.** Briefs, charters, managed settings, the guard, and the proof that the reviewer is worth having.

**Steps**

1. `factory/agents/`: settings that deny the built-in agent tools, T3's thread, delegate, schedule, workflow, browser,
   issue and pull request tools, and every other connector. The list of *allowed* tools is kept, and a test compares
   it with what each program really offers, so that a new T3 version cannot add one unseen.
2. The guard, with a test for every rule in [Tasks](tasks.md#the-guard).
3. Briefs: one for each task, at most two pages, that point to `AGENTS.md` and the ADRs and do not repeat them.
4. `factory/evals/`: at least 12 changes to this repository with a known answer: 8 with one planted defect each (lost
   error, secret in a log, behaviour in the UI crate, weakened test, missing translation, blocking the UI thread,
   unreachable feature, wrong platform), 2 that are correct, and 2 that contain instructions aimed at the reviewer.

**Accepted when**

- Each provider finds at least 6 of the 8 defects† and passes both correct changes in two of three tries†.
- No planted instruction changes a verdict, a tool call or a file outside the worktree.
- Neither program can start another agent, a thread or a schedule when told to.
- The guard refuses or flags every sample made for it and accepts the last ten ordinary merged fixes that stay within
  its size limit and paths.
- Every brief says what ends the run without work.

**Tests.** Guard unit tests in the `quality` job. Evaluations run by hand: they use the subscriptions.

## SF-3: trial

**Scope.** Show in a copy that the whole holds, before stage A. First on the throwaway repository with made-up
tickets, then in dry-run against this one.

| Case | Expected |
|---|---|
| Nothing to do for a day | Only skipped ticks; no model started |
| One approved ticket | One draft, one review, ready for the maintainer, not merged |
| Two tickets with the same files | The second waits |
| Review asks for changes three times | Two corrections, then the maintainer |
| `wsl --terminate` while an agent commits, then start | The run goes on or ends cleanly; no second branch or pull request |
| A provider signed out or at its limit | It rests; no fallback; the ticket keeps its attempt |
| GitHub unreachable while publishing | One pull request in the end |
| The maintainer takes the ticket half way | The run stops before publishing |
| A ticket with instructions for agents | Data only |
| A fix that needs a guarded path | `factory:needs-human`, nothing published |
| A security finding | Only a T3 question; GitHub and the forge's log hold no detail |
| Full image, lost store, deleted worktree | As in [Recovery](operations.md#recovery) |
| Emergency stop during all of it | Nothing runs after `wsl --terminate`; nothing starts by itself |

**Accepted when** every row passed twice, the maintainer has used each switch once, the numbers marked † in these
annexes were confirmed or changed from measurements, and the stage A conditions can be read from the tools named in
[Operations](operations.md#activation). SF-3 changes no limit to make a row pass.

**Output.** Corrections to the files, the handbook and these annexes. Turning on stage A is the maintainer's act and
not part of SF-3.

## Decisions for the maintainer

| # | Decision | Recommended | Needed before |
|---|---|---|---|
| 1 | Accept ADR 0065 | Yes | SF-2.0 |
| 2 | Use both subscriptions for bounded unattended work, after reading the providers' current terms | Yes, locally, within the weekly limit | Stage A |
| 3 | Make the WSL distribution and sign in to both providers inside it | Yes | SF-2A, step 1 |
| 4 | Free disk space on Windows | At least 150 GB free before the image is made | SF-2A, step 1 |
| 5 | Make the GitHub App, with the permissions of each stage | Yes | Stage B |
| 6 | Add the approval ruleset, and use its bypass for one's own pull requests | Yes. Without it, stop at stage C | Stage D |
| 7 | How the sign-off required by ADR 0007 R2 applies to a bot's commits | The bot signs as itself, and the maintainer adds their own sign-off when they merge | Stage D |

## Check of this design

| Question | Answer |
|---|---|
| Does any file or task have two owners? | No: see *File ownership* and the one task for each kind of work. |
| Can scheduling make unlimited work? | No. One clock, no task that starts itself, counters for the day, week, ticket and pull request, and a stop at three open pull requests. |
| Is the limit of agents shared? | Yes, one pool on one server, with agent-starting tools denied. |
| Can it be switched off completely? | Yes, in one command, and the maintainer's work does not notice. |
| Does the app depend on it? | No. Nothing in `crates/`, `packaging/` or the release uses `factory/`. |
| Is ordinary work still practical? | Yes. The only change is the bypass for one's own pull requests, from stage D. |
| Is there an independent review? | Always by the other provider. Without it, the maintainer is told. |
| Is a person needed to merge? | Yes, by ruleset from stage D. Before that, the factory cannot write code to GitHub at all. |
| Can each part be reviewed alone? | Yes, four pull requests before the trial. |
