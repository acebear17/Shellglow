<!-- SPDX-License-Identifier: GPL-3.0-only -->
# ADR 0063 — Recommended policy is a starting value

- **Status:** Accepted
- **Date:** 2026-12-15
- **Amends:** [ADR 0004](0004-runtime-data-and-enterprise-management.md) M2 (the order of the sources) and
  [ADR 0021](0021-amendments-to-the-founding-adrs.md) R11 (which policy stops the updater)
- **Relates to:** AGENTS.md "Policy"; [ADR 0020](0020-vault-file-cryptography-and-user-binding.md) D12

## Context

ADR 0004 M2 puts recommended policy above the person's own setting, and the code followed it: a recommended value
won and locked the setting, just like a managed one. The help and the settings screen say otherwise ("Recommended
policies only choose the starting value. You can still change it in Settings"), and so does the installer, whose
three properties write recommended values as defaults. An administrator who recommended something enforced it
without meaning to, and had no way to only suggest (issue #154).

## Decisions

1. **The order is managed (machine, then user), the person's own choice, recommended (machine, then user), the
   default.** Managed policy fixes a setting and locks it. Recommended policy never locks one.
2. **Only a choice the person made counts as theirs.** Until then the recommended value applies, and a new
   recommendation replaces the old one. A choice stays through restarts, through another recommendation and when
   the recommendation goes. Giving it up goes back to the recommended value.
3. **A setting policy can only tighten keeps that rule.** Managed limits all apply on top of whatever the person
   chose, as before. A recommended limit makes the default stricter, never looser, so recommending AI access on
   doesn't turn it on. A stored choice that can't be read still counts as the strictest value.
4. **Never is still the person's only** (ADR 0020 D12): a recommended 0 for a timer counts as the default, as a
   managed 0 does.
5. **A recommended `updates.check` of off starts updates off, and the person may turn them on.** Only managed policy
   or the per-machine installer makes updates the organisation's.
6. **The window says which is which.** A managed setting is locked and says so. A recommended one says so, stays
   free, and offers the way back when the person chose otherwise. About → Policies shows a recommendation the
   person didn't follow as not in effect.

Policy is still read once, as Shellglow starts; a change to it applies from the next start.

## Consequences

- An administrator who relied on a recommended value to enforce something has to set it as managed policy. The
  release notes have to say so.
- Settings without a control (such as `forwarding.enabled`) keep the recommended value in practice: there is nowhere
  to choose otherwise.

## Alternatives

| Alternative | Why not |
|---|---|
| Keep the lock, and change the help and the installer's text | Two names for one thing, and no way to only suggest a value. Windows administrators know the two kinds apart from other programs' templates. |
| Let recommended limits tighten the person's own choice | The installer's `SHELLGLOW_AI_ACCESS=0` would still forbid AI access to everyone, which a managed policy is for. |
