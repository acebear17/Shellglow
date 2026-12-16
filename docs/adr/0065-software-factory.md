<!-- SPDX-License-Identifier: GPL-3.0-only -->
# ADR 0065 — Software factory

- **Status:** Proposed
- **Date:** 2026-12-16
- **Relates to:** ADR 0004 (budgets), ADR 0007 (repository rules), ADR 0020 (vault), ADR 0021 (founding changes),
  ADR 0057 (one Shellglow for each account)

Nothing described here runs. This record and its annexes are a design. No workflow, scheduled agent, label,
ruleset, app or credential was created for it.

| Annex | What it settles |
|---|---|
| [Architecture](0065-software-factory/architecture.md) | Services, boundaries, what each tool was verified to do, diagrams |
| [Tasks](0065-software-factory/tasks.md) | Every task, its limits, the issue and pull request lifecycle, concurrency |
| [Quality](0065-software-factory/quality.md) | The ratchet and how the real app is tested |
| [Operations](0065-software-factory/operations.md) | Security, emergency stop, recovery, cost, what the owner sees, activation stages |
| [Implementation](0065-software-factory/implementation.md) | SF-2A, SF-2B, SF-2C and SF-3: contracts, file ownership, acceptance, merge order |

## Context

Shellglow has one maintainer and strong automatic checks: ten required checks, a nightly run and a Saturday run.
Those checks test code, not the program people open. The largest group of open issues shows the gap: 24 of the 26
issues open on 2026-12-16 carry `audit:integration`, which are features that work in core and that the app does not
fully offer. UI tests run in Slint's testing backend and not in the production window, so they could not see this.

The maintainer wants agents to look for such problems, confirm them, fix the ones they approve and review each
other, without growing a system that costs more attention than it saves.

## Decisions

1. **T3 Code Workflows run the factory.** One deterministic dispatcher, every 15 minutes, starts everything else.
   There is no server, database, queue or dashboard of our own.
2. **The factory lives in its own WSL2 distribution**, with its own T3 Code server and its own sign-in to Claude and
   Codex. Windows drives and Windows programs are switched off inside it. The vault folder belongs to the operating
   system account and not to the profile, so an agent on the maintainer's account could reach the real vault
   whatever profile it used (ADR 0020, ADR 0057).
3. **Agents hold no GitHub credential.** A small local program, the *forge*, owns a GitHub App key under another
   Linux user and offers a short list of verbs. It has no verb to merge, approve, release or change settings.
4. **Three brakes stand before `main`:** the repository's checks, a review by a different provider's model with a
   fresh context, and the maintainer's approval. A new ruleset makes the third one a rule and not a habit. The
   maintainer creates it.
5. **The maintainer chooses what is built.** An agent may confirm a problem. Only the maintainer's `factory:ready`
   label makes it work to do, and editing the issue afterwards voids the label.
6. **At most three agents run at once, and one of them compiles.** Work waits when three factory pull requests
   wait for the maintainer.
7. **Deterministic first.** Six tasks use a model. Regressions, performance, dependencies and release checks stay in
   the scripts and workflows the repository already has, and the factory reads their results.
8. **The real app is tested from outside**, through the accessibility tree, with the unmodified release build, in a
   disposable container or hosted runner. The app gets no test hooks.
9. **Everything starts off** and is switched on in five stages, each with a measured condition to go on or back.
10. **Factory sources live in `factory/` in this repository** and do nothing there. The maintainer installs them
    from `main`. The app, its build and its packages never depend on them.

## Why

- T3 Code is already used for this project, and version 0.1.15 provides what the factory would otherwise have to
  build: durable steps, shared limits, run keys against duplicates, questions to a person and a transactional store.
- The vault decision rules out the cheaper option of running agents beside the maintainer's own session.
- A pull request needs no approval today, and `gh` on the maintainer's account can merge a green one. Instructions
  in a prompt are not a brake. A missing credential and a ruleset are.
- The unmodified 0.2.1 package was driven from outside in a container on 2026-12-16: it added a host, was killed,
  restarted with the host still there and reached a real server's host-key question. This needs no change to the app.

## Costs and risks

- **Setup by the maintainer:** a WSL distribution, a GitHub App, a ruleset and two sign-ins. This is the price of
  keeping agents away from the vault and from `main`.
- **Their own pull requests change too.** The author of a pull request cannot approve it, so the maintainer merges
  their own through the ruleset's "for pull requests only" bypass.
- **Subscription limits are shared** with the maintainer's ordinary use. Neither provider publishes a guarantee for
  unattended use of a personal plan, and both can change their terms. The factory stops when a limit is reached and
  never falls back to paid use.
- **T3 Workflows is a Labs feature** and may change. The rules live in plain files and in the forge, so
  another orchestrator could replace it.
- **A WSL distribution is not a security boundary against a hostile program.** It protects against mistakes and
  ordinary prompt injection. [Operations](0065-software-factory/operations.md#security-and-privacy) lists what remains.
- **Windows-only behaviour is covered less.** It is tested on hosted runners and not by agents at first.

## Other options

| Option | Why not |
|---|---|
| Agents in GitHub Actions | Subscription sign-in is not meant for it on a public repository, so it needs paid API use, and it puts a model credential next to untrusted text. Actions keep the deterministic work. |
| T3 scheduled tasks alone | One prompt on a timer. No shared limit, no key against duplicates, no stored steps. |
| The same workflows on the maintainer's Windows account | Cheapest to set up. Reaches the real vault, SSH keys and a GitHub login that can merge. |
| Agents on Windows in Windows Sandbox or Hyper-V | Both are off on this computer, and neither keeps a server running between restarts without more work. Windows Sandbox remains an option for Windows journeys. |
| A separate computer or rented server | Better isolation, with a running cost and a second machine to look after. The design moves there unchanged if wanted. |
| A fork owned by a second GitHub account | Removes write access to this repository altogether. It needs a second account and loses labels and same-repository checks. It is the fallback if the ruleset turns out not to hold. |
| An orchestrator of our own | A product to maintain that does what T3 Code already does. |

## What accepting this means

Accepting the record allows SF-2A, SF-2B and SF-2C to be written, as reviewed pull requests, with every trigger off.
It does not switch anything on. Each stage in
[Operations](0065-software-factory/operations.md#activation) needs its own decision.
