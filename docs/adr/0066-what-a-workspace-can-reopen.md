<!-- SPDX-License-Identifier: GPL-3.0-only -->
# ADR 0066 — What a workspace can reopen

- **Status:** Proposed
- **Date:** 2026-12-16
- **Relates to:** [Embedded desktops](0038-embedded-remote-desktops.md), [desktop security](0040-remote-desktop-security-and-policy.md) and [local shell folders](0065-local-shells-say-which-folder-they-are-in.md)

## Context

A saved local pane currently says `"shell":"local"` whether the person picked Bash or sh. The opener takes
the first shell in the current list. A script, a replay and an interactive shell can all have no host.
The absence of a host alone tells us too little to reopen a pane. Treating every local program as a launch
command would also let a workspace save script bodies, command arguments or environment values.

The saved tab has a title, layout and pane list. The live tab also knows which pane is active, which
window owns it and whether the person renamed it. Restoring a saved title with the rename flag cleared
allows the next terminal title update to replace the person's name.

## Proposed decision

1. Keep the existing JSON records in the profile database. For an explicitly picked local shell,
   write its executable identity in the existing `shell` field. On open, match a program in the shell
   chooser and build its arguments and folder integration through the ordinary local-session path.
   Record the choice at launch, before integration modifies the program. When the launch action requests
   the application default, record that intent as a distinct pane kind and resolve it at open time.
   Report an unavailable executable by name.
2. Save host-backed panes by durable host id. Resolve personal and managed hosts through the current
   host catalogue and apply current protocol, trust and policy checks. Desktop panes keep only their
   host reference and content kind as agreed in ADR 0040. Omit transient destinations, scripts and
   replays and identify the affected panes in the save result. Use a user-defined title or a safe
   content label in feedback about a command-launched pane.
3. Keep the ordered tab array and layout tree. Add optional tab members for a user-defined title flag,
   the focused pane id, a workspace-local window number and selection within that window. Assign window
   numbers in snapshot order, with zero for the main window. Recreate groups of surviving tabs together.
   Missing window information places a tab in the main window. The selection rule below applies.
   For an old title with unknown origin, retain its text. For new records, a host-derived title follows
   the current host and a user-defined title survives terminal title updates.
4. On restore, discard invalid leaves individually and collapse one-sided splits. Preserve relative order
   and split ratios among survivors. Select the saved pane and tab when available, otherwise the first
   surviving pane or tab in that group. Present skipped entries together. Open a shell in its recorded
   folder only if available, and identify any folder that could not be restored.

## Compatibility and consequences

Existing rows need no database rewrite. At the read boundary, classify an old pane containing
`"shell":"local"` as missing its shell identity. Pass it through the ordinary skipped-pane reporting
path. For example, an old workspace containing that marker beside a saved SSH host opens the SSH pane
and tells the person which tab needs a shell choice. Opening the workspace leaves its saved record
intact. Choosing a shell and saving writes its explicit identity. New saves never emit the old marker.
Cover the mixed workspace with a literal old record in the profile compatibility fixture.

The restore path may launch only a discovered shell or a session the current host catalogue can open.
Working directories and user-defined names are ordinary workspace metadata. Command lines, environment
variables, credentials, approval answers and provider state have no representation in the new fields.
