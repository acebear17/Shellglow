<!-- SPDX-License-Identifier: GPL-3.0-only -->
# Software factory: operations

Annex to [ADR 0065](../0065-software-factory.md). A design: nothing here runs. † marks a starting value, as in
[Tasks](tasks.md).

## Security and privacy

### Who may do what

| | Read sources | Read issues | Write issues | Push `factory/*` | Open pull requests | Approve, merge, release, settings |
|---|---|---|---|---|---|---|
| Agents | Yes | Only what the workflow passes on | No | No | No | No |
| Workflows | Yes | Through the forge | Through the forge | Through the forge | Through the forge | No verb exists |
| Forge | Yes | Yes | Five labels, own tickets | Yes | Yes, as drafts | No verb exists |
| Maintainer | Yes | Yes | Yes | Yes | Yes | **Yes** |

By task, below the agents' shared limits:

| Task | May change files | Forge verbs its workflow uses |
|---|---|---|
| `dispatch` | No | `snapshot`, `claim`, `release`, `label`, `mark-ready` |
| `signals` | No | `ci-results`, `create-issue`, `comment`, `reopen-issue` |
| `inspect` | Thrown away | `create-issue`, `reopen-issue` |
| `explore` | Thrown away | `read-issue`, `comment`, `label` |
| `implement`, `rework`, `ratchet` | Own worktree | `read-issue`, `publish` |
| `review` | Thrown away | `post-verdict`, `label` |
| `candidate` | Thrown away | `ci-results` |

### GitHub App permissions

They grow with the stages. Each increase is a request that the maintainer accepts on GitHub.

| Stage | Permissions |
|---|---|
| A | No App. Public data is read without an account. |
| B | Issues: write. Contents, pull requests, checks, actions: read. |
| C | Also pull requests: write. |
| D | Also contents: write. **Only after** the approval ruleset is active and was tested. |
| Never | Workflows, administration, secrets, environments, packages, security events. |

With *contents: write* an App can merge what the rules allow, and today they allow a green pull request without an
approval. That is why the ruleset comes first.

**The ruleset.** A second one, `protect-main-approval`, targets `main` and requires one approval, also for the last
push, from a code owner. `.github/CODEOWNERS` names the maintainer for everything, so an approval by the App or by
anyone else does not count. Its only bypass is *Repository admin*, *for pull requests only*, because authors cannot approve themselves.
`protect-main` stays as it is, with nobody who can bypass it, so no one can skip the checks. SF-2A proves the
combination on a throwaway repository, including that the App's token cannot merge. If it can, the factory stays in
stage C.

### Untrusted text

Issues, comments, code, logs, web pages and program output are data.

- Work never starts because of a stranger's text. The maintainer's label is checked by who added it and when.
- The forge drops comments by others before an agent sees them, and says that it did.
- Text goes into a brief between markers, with the rule that it cannot change the task. This helps and is not relied
  on: the limits above hold even if an agent follows bad instructions.
- What an agent returns is checked against a schema. Titles, branch names and markers are built by the forge from
  checked parts. No returned text reaches a shell.
- Before publishing, the forge looks for secrets, personal paths, e-mail addresses and files that are not text.

### What the isolation does not stop

- A hostile program as `factory` could use the two subscription sign-ins of that account, call the forge within its
  limits, or change T3's store. This is why the stage, the write limits and the trust in labels are in the forge's own
  root-owned policy, and not in the store.
- A kernel fault could reach other WSL distributions or Windows.
- Builds and agents need the network. Outgoing traffic is not filtered at first. QA containers have none.
- An agent on the **maintainer's** account signs in to GitHub as the maintainer. It can add `factory:ready`, or use
  the bypass. No technical rule on GitHub can tell the two apart.

### Security findings

A finding that fits `SECURITY.md` never becomes an issue, comment, branch name, commit or pull request text. The run
keeps it in T3 as a question for the maintainer, who decides whether to open a private advisory in the Security tab
and works there by hand. `create-issue` refuses the category `security`. The factory has no permission for advisories
and makes no scanner alerts. The existing CodeQL, secret scanning and advisory checks stay as they are.

### Privacy

No telemetry, analytics or new service. Only the two model providers and GitHub receive anything: public sources,
ticket text and synthetic evidence. Screenshots show made-up data and still never leave the distribution.

## Brakes

1. **Checks** decide facts. Red means no review.
2. **Independent review** by the other provider, without the author's reasoning.
3. **The maintainer** approves and merges. No run, label or time limit replaces this.

## Switches

| Want | Do | Effect |
|---|---|---|
| **Stop everything now** | `wsl --terminate shellglow-factory` on Windows | Every agent, build and container ends. Nothing starts until the maintainer opens it again. |
| Stop it on GitHub, from any device | Suspend the App's installation | Nothing can be written. |
| Pause new work | `t3 workflow store set factory/enabled false` | Running work finishes. |
| Pause and hold runs | Turn off Labs → Workflows in that T3 | Runs pause and continue later. |
| One task | `t3 workflow store set task/<name>/enabled false` | |
| One provider | `t3 workflow store set provider/<id>/enabled false` | Its work waits. |
| Go back a stage | Edit the stage in `/etc/factory/policy.json` as root | The forge refuses the later verbs at once. |
| Run one thing by hand | `t3 workflow start <task> --input … --key …` | The same limits apply. |
| Try without writing | `t3 workflow store set factory/dry-run true` | Forge calls return what they would do. |
| Remove it | `wsl --unregister shellglow-factory`, delete the App | Development goes on unchanged. |

Missing values mean *off*: `factory/enabled` is false and `factory/dry-run` is true until set.

**`halt`.** The factory stops itself, and only the maintainer starts it again, when: an agent could not be stopped;
the dispatcher failed three times in a row; the forge refused a guarded path from the same task twice in a day; the
free space is below the floor after cleaning; or what the store and GitHub say cannot be reconciled.

## Recovery

| What happened | What follows |
|---|---|
| An agent dies | T3 tries once more. Then the run ends, the claim is released and the attempt counts. |
| An agent runs too long | The turn is stopped. No retry. |
| A result does not fit its schema | Two requests to correct it, then a failure. |
| The computer restarts | The factory is off. When started, T3 continues from finished steps, and the first tick reconciles claims, branches and pull requests. |
| T3 is updated | The maintainer pauses, updates both sides, runs the self-test and goes on. Versions of T3 are tried in dry-run first. |
| A provider's limit is reached | That provider rests for six hours†. The run ends without using up an attempt. No other provider or API key is used instead. |
| GitHub cannot be reached | The tick skips. Publishing is repeated with the same key and does not open a second pull request. |
| The forge crashes after pushing | The next call finds the branch and goes on from there. |
| The store is lost | Rebuilt from labels, markers and branches. Counters start at their maximum for that day. |
| `main` is red | Nothing new is implemented. `signals` files the ticket. |
| The disk is full | Only recorded things of ended runs are removed. If that is not enough: `halt`. |
| An attempt leaves unpublished commits | The worktree stays. Its path is in the escalation. |

## Cost

### Money

No extra subscription, API key, server or paid runner. GitHub's standard runners are free for public repositories.
Two subscriptions that the maintainer already has are used.

### Model use

There is no published number of runs a plan allows, so none is given here. What can be compared is the project's own
use. 68 agent sessions on this repository between 10 and 16 December 2026 were measured (totals only):

| For one session | Lower quarter | Median | Upper quarter |
|---|---|---|---|
| Model calls | 38 | 60 | 165 |
| Output tokens | 26,000 | 71,000 | 173,000 |
| Read from cache | 4.6 million | 10.1 million | 35.5 million |

Assumption: a factory run is like a median session. Stage A replaces this with measurements.

| | Typical, stage E | Limit† |
|---|---|---|
| Runs with a model, a day | 4 to 5 | 10 |
| Runs with a model, a week | 30: `inspect` 5, `explore` 6, `implement` 5, `review` 8, `rework` 4, `ratchet` 2 | 40 |
| Output tokens, a week | about 2.1 million | 6.9 million at the upper quarter |
| Next to ordinary use (about 79 sessions a week) | +38% | +51% |
| Runs without a model | 96 dispatcher ticks a day, nearly all `skip` | Same |

### Subscriptions

| | |
|---|---|
| Who uses what | About two thirds of the runs on Claude and one third on Codex. |
| Pressure | The same limits serve the maintainer's own sessions. The weekly limit above exists for that, and `policy.json` can hold working hours. |
| Claude | Anthropic says that advertised limits "assume ordinary, individual usage of Claude Code and the Agent SDK" ([legal and compliance](https://code.claude.com/docs/en/legal-and-compliance)). |
| Codex | OpenAI calls API keys the right way to authenticate automation, and says not to use the account sign-in for public repositories in CI ([CI sign-in](https://learn.chatgpt.com/docs/auth/ci-cd-auth)). The factory runs on the maintainer's computer and not in CI. |
| Conclusion | Local, bounded use through the unmodified programs is the closest to ordinary use. Whether it is accepted as such is **to verify** with each provider's current terms, and is the maintainer's decision. API use is a possible replacement with its own cost, and is not configured. |

### Computer

Measured on this machine: 16 logical processors, 68 GB of memory, about 120 GB of free disk. The Cargo targets of
existing checkouts use about 289 GB.

| | Value |
|---|---|
| Idle | T3's server and a tick every 15 minutes. SF-2A measures it. |
| Working | 8 compiler jobs† and 24 GB† at most, through a cgroup |
| Disk | 60 GB image†, plus the distribution itself. A single debug target here was between 11 and 47 GB in separate checkouts, which is why only one run compiles. |
| Before a build | At least 25 GB† free in the image, and no other build |

The maintainer frees space on Windows first. The factory never deletes anything there.

### Actions

A pull request that touches the app takes about 100 to 115 runner minutes today, added up over its jobs. Seven factory
pull requests a week with some corrections give about 11 runs, so some 1,200 minutes a week, all on free standard
runners. The Windows journeys add one job a night of at most 20 minutes†. No new cache: the store is at its 10 GB.

### Doing less

In this order, and all without a model: the switches, the stage, the hour, the provider's rest, the day's and week's
counters, the limit on open pull requests and unconfirmed tickets, whether anything changed, and the disk. Only then
does a model start. A pull request from the factory is pushed once with all its changes, not commit by commit.

## What the maintainer sees

| Question | Where |
|---|---|
| What is running or waiting? | T3's workflow list; titles name the ticket |
| What failed, and why? | `t3 workflow list --status stopped`, `--status paused` |
| What was finished? | Merged pull requests from `factory/*` branches; T3's list by tag |
| Who has a ticket? | `factory:working` and its claim comment, or the assignee |
| What needs me? | `factory:needs-human`, pull requests ready for review, T3's questions |
| What is switched off? | `t3 workflow store list` |
| What keeps failing? | Runs by tag; three failures of a task in a row switch it off with one question |
| What gets better? | The ratchet's lists and `docs/dev/ci.md`'s existing reports |
| What is not covered? | Exceptions in the ledger, and `not covered` in `candidate` |

Nothing is written when all is well. There is no daily summary, report file or dashboard. One problem gives one
notice: a question in T3 or a label on GitHub, not both.

## Activation

Everything is off after installation. The maintainer moves the stage by hand, and only one step at a time.

| Stage | What is on | Go on when | Go back when |
|---|---|---|---|
| **A** Look | By hand: `inspect` and `candidate`, dry-run, no GitHub App | 10 runs; every finding checked by the maintainer, at least 7 in 10 real†; no process, file or container left behind; use measured | Anything outside `/factory` was touched |
| **B** File | `dispatch`, `signals`, `inspect`, `explore`; issues only | 2 weeks; 15 tickets; no duplicate; at most 2 in 10 false† | Two duplicates, or 3 false positives in a row |
| **C** Review | `review` on pull requests the maintainer names | 10 reviews; at least 3 useful findings; no approval or merge possible in the test; seeded defects found (see [SF-3](implementation.md#sf-3-trial)) | A review with invented facts, twice |
| **D** Fix | `implement`, `rework` for `factory:ready` tickets, 1 a day† | 10 merged pull requests; at most 2 needed the maintainer to rewrite them; none reverted; corrections 1 or fewer on average | A revert because of a regression; a guarded path reached a pull request; `main` red because of the factory |
| **E** Improve | `ratchet`, 2 implementations a day† | Stays, with a look every month | Any reason above, or the maintainer has no time to review |

To go back means one line in `policy.json`. Open pull requests stay for the maintainer. **At any stage the factory can
be stopped without any effect on building, testing, reviewing or releasing Shellglow**, because nothing in those
depends on it.
