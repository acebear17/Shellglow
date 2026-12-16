<!-- SPDX-License-Identifier: GPL-3.0-only -->
# Software factory: architecture

Annex to [ADR 0065](../0065-software-factory.md). A design: nothing here runs.

## Words

The terms are those of the [`software-factory` skill](https://github.com/mattpocock/skills/tree/4cf254eb8ad1036500595515332f8b3030c25cce/skills/in-progress/software-factory)
by Matt Pocock (read at commit `4cf254e`, where it is marked in progress).

| Term | Here |
|---|---|
| **Task** | One kind of work with a trigger, limits and an end, such as `review`. |
| **Trigger** | What starts a task. Only a clock and the maintainer do. |
| **Run** | One execution of a task. It never waits for a person while it holds a place. |
| **Runner** | Where a run executes: the factory distribution, or a hosted GitHub runner. |
| **Ticket tracker** | GitHub Issues. |
| **Ticket source** | What files tickets: `inspect`, `signals`, people. |
| **Git host** | GitHub. |
| **Orchestrator** | T3 Code Workflows. |
| **Observability platform** | T3 Code's run list, with GitHub. |
| **Forge** | Our one added program: the only holder of the GitHub App key. |

Each statement about a tool has one of four marks:

- **Verified** (existing capability): read in the official source or documentation, or run, for the version named.
- **Proposed** (implementation): ours to build in SF-2.
- **Unsupported** (capability): the tool does not do it. The alternative is named.
- **To verify** (requires additional verification): believed, not proven. SF-2 or SF-3 proves it before anything relies on it.

## The whole

```mermaid
flowchart TB
    owner([Maintainer])
    subgraph win[Windows account of the maintainer]
        desk[T3 Code desktop<br/>own work, real vault, own gh login]
    end
    subgraph wsl[WSL2 distribution: shellglow-factory]
        subgraph uf[user: factory]
            t3[T3 Code server<br/>dispatcher, pools, store, run list]
            cl[Claude agents]
            cx[Codex agents]
            qa[QA containers<br/>rootless, no network]
        end
        subgraph ug[user: factory-forge]
            forge[forge<br/>App key, guard, write limits]
        end
    end
    subgraph gh[GitHub]
        issues[Issues and labels]
        prs[Pull requests on factory/* branches]
        ci[Actions: required checks,<br/>nightly, Windows journeys]
        main[(main)]
    end
    owner -->|pairs, watches, answers| t3
    owner -->|factory:ready, review, merge| gh
    desk -->|ordinary work| gh
    t3 --> cl & cx
    cl & cx --> qa
    t3 -->|fixed verbs| forge
    forge -->|issues, branches, pull requests| issues & prs
    prs --> ci
    prs -->|only the maintainer| main
```

There is no line from the factory to `main`, and none from the factory to the Windows account.

## Services

### Orchestrator: T3 Code Workflows

| | |
|---|---|
| **Implementation** | Workflow files in `~/.t3/workflows/` of the `factory` user, installed from `factory/workflows/` on `main`. Server started with `t3 serve`. Designed against v0.1.15. |
| **Reason** | Already in use here; durable runs, pools, keys, store and questions are built in. |
| **Responsibilities** | Clock, eligibility, limits, starting agents, passing typed results on, the run list. |
| **Boundaries** | Never talks to GitHub itself: T3's `issues.*` and `pullRequests.*` calls use the machine's own GitHub login, and the distribution has none. |
| **Reads / writes** | Reads the forge's answers and agent results. Writes its own run journal and store. |
| **Permissions / authentication** | An ordinary Linux user. The maintainer pairs their T3 client once with `t3 pair`. |
| **Persistence** | T3's database in the distribution. Claims and counters can be rebuilt from GitHub. |
| **Failure** | Runs resume from the last finished step after a restart. A failed step pauses its run. |
| **Cost** | None beyond the computer. |
| **Limits** | Labs feature, off by default. No token or cost budget for a run. |
| **Replacement** | Rules are in `policy.json`, briefs and the forge. Only the files in `factory/workflows/` would be rewritten. |

### Runner for agents: a WSL2 distribution

| | |
|---|---|
| **Implementation** | `shellglow-factory`, Debian stable, made with `wsl --import`. `/etc/wsl.conf`: `[automount] enabled=false`, `[interop] enabled=false, appendWindowsPath=false`. Docker Desktop's integration stays off for it. |
| **Reason** | Windows is the maintainer's only machine. A separate distribution has no path to the Windows account's vault folder, SSH keys or `gh` login. |
| **Responsibilities** | Worktrees, builds, QA containers, agent processes. |
| **Boundaries** | No real vault, saved host, SSH key or personal token is ever put in it. |
| **Reads / writes** | Reads public sources. Writes only under `/factory`. |
| **Permissions** | Agents run as `factory`, without `sudo` except the single forge command. |
| **Authentication** | The maintainer signs in to Claude Code and Codex inside it, with each provider's own sign-in. |
| **Persistence** | `/factory/work` is a fixed-size 60 GB ext4 image (proposed size), so the factory cannot fill the Windows disk and `df` inside tells the truth. |
| **Failure** | Nothing starts it at sign-in. After a restart of the computer the factory is off until the maintainer starts it. |
| **Cost** | Memory and processor while it works: see [Operations](operations.md#cost). |
| **Limits** | Shares a kernel with other WSL distributions. Cannot see unpushed work on Windows. |
| **Replacement** | Any Debian machine. Nothing in the design is specific to WSL. |

### Agents: Claude Code and Codex

| | |
|---|---|
| **Implementation** | T3's own provider drivers, with the unmodified command-line programs. |
| **Reason** | Two providers make the review independent. |
| **Responsibilities** | Judgement only: looking, reproducing, changing code, reviewing. |
| **Boundaries** | Their output is a typed value and, for changes, commits in their own worktree. They post nothing. |
| **Reads / writes** | Read the repository, the ticket text the forge passes on and QA evidence. Write their own worktree. |
| **Permissions** | Claude: `/etc/claude-code/managed-settings.json`. Codex: `/etc/codex/requirements.toml`. Both owned by root. Agent-starting, thread, schedule, browser and pull request tools are denied. |
| **Authentication** | Subscription sign-in, kept by each program. The factory never reads, copies or prints it. |
| **Persistence** | None. Each step is a fresh thread, except `rework`, which also starts fresh with the review as input. |
| **Failure** | A provider limit or outage pauses that provider for six hours (proposed). |
| **Cost** | Subscription use. No API key is configured, so nothing can be charged per token. |
| **Limits** | See the capability table. |
| **Replacement** | Provider and model are values in `policy.json`. |

### Git host access: the forge

| | |
|---|---|
| **Implementation** | One Python program using only the standard library and `openssl`, run as user `factory-forge` through one `sudo` rule. No daemon and no port. |
| **Reason** | T3 and the agents share a Linux user, so any file that user can read, an agent can read. The key therefore needs another user. |
| **Responsibilities** | Narrow verbs, the diff guard, write limits, the trust decision about labels, an append-only log. |
| **Boundaries** | Treats every caller as untrusted, including the workflows. Has no verb to merge, approve, close a pull request, edit a workflow, release or change a setting. |
| **Reads / writes** | Reads issues, pull requests, checks and branches. Writes issues, five labels, comments, `factory/*` branches and pull requests. |
| **Permissions** | A GitHub App on this repository only, given more rights stage by stage: see [Operations](operations.md#security-and-privacy). |
| **Authentication** | App key readable by `factory-forge` alone. Installation tokens expire after an hour and stay in the process. |
| **Persistence** | `/etc/factory/policy.json` (root) and a log under `/var/lib/factory-forge`. |
| **Failure** | Refuses. An unreadable policy, an unknown verb or an unclear state is a refusal. |
| **Cost** | None. |
| **Limits** | A program that takes over the `factory` user can call the same verbs, within the same limits. |
| **Replacement** | Any program that honours [the verb contract](implementation.md#forge-verbs). |

### Ticket tracker and git host: GitHub

| | |
|---|---|
| **Implementation** | This repository's issues, dependencies between issues, pull requests and rulesets. |
| **Reason** | Already the public record. Labels, priorities and milestones exist. |
| **Responsibilities** | The truth about what is open, approved, claimed, blocked, reviewed and merged. |
| **Boundaries** | Nothing security-sensitive goes to issues or pull requests. |
| **Reads / writes, permissions, authentication** | Through the forge. |
| **Persistence / failure** | GitHub's. When it cannot be reached, the dispatcher skips and tries at the next tick. |
| **Cost** | None. Standard hosted runners are free for public repositories. |
| **Limits** | The author of a pull request cannot approve it. T3 has no trigger for a label. |
| **Replacement** | Not planned. |

### Runner for checks: GitHub Actions

| | |
|---|---|
| **Implementation** | Today's `ci.yml`, `scheduled.yml`, `packages.yml` and `release.yml`, plus one proposed `journeys.yml`. |
| **Reason** | Clean machines for Windows and four Linux systems already exist there. |
| **Responsibilities** | Every deterministic check, and app journeys on Windows. |
| **Boundaries** | No model and no model credential. |
| **Permissions** | `contents: read`, as now. The factory cannot edit workflows: its App lacks the Workflows permission and the guard refuses the path. |
| **Reads / writes, authentication, persistence** | As `docs/dev/ci.md` describes. The shared cache is at its 10 GB limit, so the factory adds none. |
| **Failure** | A failing nightly run becomes one ticket through `signals`. |
| **Cost** | None. See [Operations](operations.md#cost) for minutes. |
| **Limits** | Hosted runners vary, so performance is only compared within a run. |
| **Replacement** | The scripts run on any machine. |

### Observability: T3 Code and GitHub

| | |
|---|---|
| **Implementation** | T3's run list with titles, tags and subjects, `t3 workflow list`, GitHub's label and pull request lists. |
| **Reason** | Both exist and the maintainer already has them open. |
| **Responsibilities** | Answers what runs, waits, failed and who owns it: see [Operations](operations.md#what-the-maintainer-sees). |
| **Boundaries** | No dashboard, report file or telemetry. |
| **Remaining fields** | Those of T3 and GitHub above. |

## What was verified

### T3 Code 0.1.15

Read in the source of tag [`v0.1.15`](https://github.com/pingdotgg/t3code/tree/v0.1.15), mainly its
[workflow skill](https://github.com/pingdotgg/t3code/blob/v0.1.15/skills/t3-workflows/SKILL.md) and
[user documentation](https://github.com/pingdotgg/t3code/blob/v0.1.15/docs/user/workflows.md).

| Capability | Mark | Consequence |
|---|---|---|
| Durable workflows in `~/.t3/workflows/*.ts`, or the folder in `T3CODE_WORKFLOWS`, reloaded on change | Verified | Orchestrator |
| Off until Settings → Labs → Workflows is on; switching it off pauses runs | Verified | A soft stop |
| Workflow files found in a repository | **Unsupported** | An install script, run by the maintainer |
| `every` (one minute or more; missed ticks become one run), `daily`, `webhook` | Verified | `every("15 minutes")` |
| `issues.opened` and `pullRequests.opened`, polled about once a minute | Verified | Not used: they also fire for strangers' text |
| A trigger for a label or an edit | **Unsupported** | The dispatcher asks GitHub |
| `within(pool, { limit })` shared by all workflows of the server | Verified | Three agents, one build |
| A paused or cancelled run gives its place back at once | Verified | Agents use `agent.try`; see [Tasks](tasks.md#concurrency) |
| A pool counts agents that an agent starts itself | **Unsupported** | Those tools are denied |
| Run keys that stay unique across versions | Verified | No duplicate runs |
| Typed agent results, with two requests to correct them | Verified | Results are data, not prose |
| A worktree for each step from `origin/main` | Verified | Isolation between agents |
| A timeout for each attempt | Verified | Maximum times |
| An attempt that dies is retried once by itself; a timeout is not | Verified | Counted in the limits |
| `ask` with a timeout | Verified | Escalation |
| A token or cost budget | **Unsupported** | Limits on runs and time |
| Codex modes: `auto` is workspace-write with automatic approval review; `full-access` is no sandbox | Verified | `auto` by default |
| `auto` is enough for Cargo builds and rootless containers | To verify | SF-2A; otherwise `full-access` inside the distribution |
| `t3 serve` in a WSL distribution without systemd, paired with the desktop | To verify | SF-2A |
| A managed policy at `/etc/t3code/policy.json` | Verified | Limits clients and modes |
| A different account for each agent | **Unsupported** | The forge runs as another user |

### Claude Code and Codex

| Capability | Mark | Source |
|---|---|---|
| Deny rules in managed settings win over every other level, and a bare tool name removes the tool | Verified | [Permissions](https://code.claude.com/docs/en/permissions), [settings](https://code.claude.com/docs/en/settings) |
| `requirements.toml` limits Codex features and sandbox modes | Verified | [Managed configuration](https://learn.chatgpt.com/docs/enterprise/managed-configuration) |
| Codex's own sub-agents can be turned off through `multi_agent` | To verify | The flag exists in the installed version and is marked deprecated |
| T3's `t3_submit_output` tool still works when the other T3 tools are denied | To verify | Denying `mcp__t3-code__*` would also remove it, so the denied tools must be listed one by one |
| Subscription sign-in for local, unattended runs | To verify | See [Operations](operations.md#subscriptions) |
| Subscription sign-in for agents in public-repository CI | **Unsupported** for Codex | [Codex account sign-in in CI](https://learn.chatgpt.com/docs/auth/ci-cd-auth) says not to |

### GitHub and WSL

| Capability | Mark | Source |
|---|---|---|
| A ruleset bypass "for pull requests only" | Verified | [Creating rulesets](https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/managing-rulesets/creating-rulesets-for-a-repository) |
| Two rulesets on one branch add up, the stricter one winning, with the bypass applying to its own ruleset only | To verify | SF-2A, on a throwaway repository |
| Authors cannot approve their own pull request | Verified | [About reviews](https://docs.github.com/en/pull-requests/collaborating-with-pull-requests/reviewing-changes-in-pull-requests/approving-a-pull-request-with-required-reviews) |
| Editing workflow files needs the App's separate Workflows permission | Verified | [App permissions](https://docs.github.com/en/apps/creating-github-apps/registering-a-github-app/choosing-permissions-for-a-github-app) |
| `blocked by` between issues | Verified | [Issue dependencies](https://docs.github.com/en/issues/tracking-your-work-with-issues/using-issues/creating-issue-dependencies) |
| Standard hosted runners are free for public repositories | Verified | [Actions billing](https://docs.github.com/en/billing/concepts/product-billing/github-actions) |
| `automount` and `interop` can be switched off | Verified | [WSL configuration](https://learn.microsoft.com/en-us/windows/wsl/wsl-config) |
| A systemd service keeps a distribution running | **Unsupported** | The server runs in a window the maintainer opens: [systemd in WSL](https://learn.microsoft.com/en-us/windows/wsl/systemd) |
| Windows Sandbox on this computer | Off | Optional later |

### Driving the app

| Capability | Mark |
|---|---|
| The release package runs in a container without network, under its own account, with a virtual display | Verified: 0.2.1 on Debian, 2026-12-16 |
| Buttons, fields and text are reachable through AT-SPI, and a host can be added that way | Verified in the same run |
| The data survives a kill and restart, and a connection reaches the host-key question | Verified in the same run |
| Sign-in, terminal text, the vault, file transfer, remote desktop, high DPI | To verify: SF-2B |
| Windows UI Automation in a hosted runner's session | To verify: SF-2B's first step |

## Repository facts the design relies on

Read at `6aac8b9`.

- `protect-main` requires a pull request, squash, ten checks and resolved conversations, and **no approval**. Nobody
  can bypass it. Auto-merge is allowed.
- `scripts/quality/architecture.py` has an `ACCEPTED` list that is empty, and `TEST_ONLY` keeps Slint's testing
  backend out of the shipped app.
- `scripts/quality/coverage.toml` has `enforce = false`, with a target for each part.
- `scripts/ci-changes.sh` builds nothing for `docs/adr/*`, and everything for a folder it does not know. SF-2.0 adds
  `factory/*` to the first group.
- `crates/shellglow-ui/tests/idle.rs` starts the real program with `--profile`. That profile does not move the vault
  folder, which is one more reason never to run the full suite as an agent on the maintainer's account.
