<!-- SPDX-License-Identifier: GPL-3.0-only -->
# ADR 0037 — Policy can choose which AI programs may use AI access

- **Status:** Accepted (2026-12-11)
- **Date:** 2026-12-11
- **Relates to:** ADR 0016 §1 (a key per program) and §4 (assistants on the web); ADR 0032 §5
  (`ai_assist.allowed_providers`); ADR 0004 #2 and AGENTS.md (policy can only tighten).

## Context
Managed deployments can limit the AI apps that AI Assist sends to (`ai_assist.allowed_providers`), but nothing
limits which AI programs reach Shellglow through MCP. An organisation that approves, say, Claude Code and Codex
has no way to keep Cursor, Windsurf or a program set up by hand out.

## Decision
1. **A new setting, `ai_access.allowed_programs`**, a string list that policy can only shorten (`tighten = "lower"`).
   Its values are the ids of the programs Shellglow can connect (ADR 0016 §1: `claude-code`, `claude`, `codex`,
   `cursor`, `gemini`, `lmstudio`, `vscode`, `windsurf`), and `other` for a program that comes in without a key,
   set up by hand with the command. The default lists them all, so nothing changes until policy sets it. Empty
   means none. Layers intersect, as `allowed_tiers` does. A test keeps the values equal to the programs
   Shellglow knows how to connect, so a new one can't be added without a policy name.
2. **The gate enforces it.** `PermissionSet::closed_for` refuses every call from a program that isn't listed, with
   "your organisation doesn't allow this program to use AI access", and such a program sees no tools. Because
   `closed_for` is the one check every call, tool list and shared host goes through, there is no other path.
   `Core::connect_program` refuses to give a key to a program that isn't listed. The local door asks `closed_for`
   too, so such a program is turned away with the reason as it connects, and takes no place from one that is listed.
3. **Assistants on the web keep their own setting.** The program `web` is not in this list: `ai_access.web_allowed`
   (default off, ADR 0021 R1) already governs it, and one setting per door is clearer to administrators than two
   that must both allow it.
4. **The AI access page follows it.** "Add an AI program" no longer offers programs that aren't listed, and says
   the organisation allows only some. It hides "Another program" (the command) when `other` isn't listed. A program
   that is already connected stays shown, so the person can disconnect it; its calls are refused meanwhile.

## Consequences
- As ADR 0016 §1 says of keys, other programs of the same person can read a connected program's settings file and
  its key. This setting therefore keeps out well-behaved programs, which is what an organisation's approved list
  is for; it is not a boundary against hostile software running as the person. Leaving out `other` closes the
  easiest way around it, a program set up by hand without a key.
- Nothing changes for anyone whose policy doesn't set the key.
