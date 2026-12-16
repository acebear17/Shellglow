<!-- SPDX-License-Identifier: GPL-3.0-only -->
# ADR 0054 — Highlighting profiles a person and an organisation can change

- **Status:** Accepted (2026-12-16)
- **Date:** 2026-12-11
- **Relates to:** ADR 0004 (managed hosts), ADR 0006 (policy), ADR 0021 R4 (the software renderer), ADR 0033
  (Settings' pages)

## Context

Terminals colour words in output with one of six fixed sets of rules: `none`, `standard`, `shell`, `network`,
`log` and `sql`. A host can pick one; otherwise `terminal.keyword_highlighting` gives `standard` or nothing. A
person can't change a rule, and people who run network gear, hypervisors or clusters get little from the six.

Rules already run while rows are painted, so they never touch the terminal's text. That stays: it is what keeps
copying, searching, recordings and what programs receive free of any effect from highlighting.

## Decision

### 1. One engine, extended

`terminal::highlight` stays the only engine. A rule gains a description, exact text beside regular expressions,
whole words, case, a capture group to colour, a background, exact colours (`#rrggbb`) beside the palette's
numbers, italic, an on/off switch, and whether it leaves colours given by programs alone. Each new field has a
default that reads a rule written before it exactly as it worked. Earlier rules win where two overlap.

The regular expressions are those of the `regex` crate: they run in linear time, so no pattern can hang a
terminal. The price is no look-around and no back-references. Each pattern is limited in length, nesting and
compiled size; a rule that can't be used is skipped and its reason shown beside it, and the others go on.

### 2. Profiles have ids that names don't change

A profile is an id, a name, a description and its rules. Hosts, settings and sessions keep the id. The six ids
stay. A changed built-in profile is kept under its own id, so every host that names it follows, and restoring it
removes the copy. Others get `custom-…` ids. They are items in the store that holds hosts: saving, undo and
atomic batches are its own, and nothing is migrated.

### 3. What a terminal uses

In order: what the organisation decided; the session's own choice, kept only until it closes; the host's; the
default (`terminal.highlight_profile`) while `terminal.keyword_highlighting` is on. A choice of a profile that is
gone falls to the next.

### 4. Built-in profiles

Twenty more come with Shellglow, for systems and tools people reach from it. Their patterns are written here, not
taken from elsewhere, and tested against made-up output in `tests/fixtures/highlight`, where what each one
colours can be read and reviewed.

### 5. Files

Profiles are shared as JSON: `{"format": "shellglow-highlighting", "version": 1, "profiles": […]}`, described by
`policy/highlight-profiles.schema.json`. It holds rules and nothing that runs. A file is at most 512 KB and 64
profiles of 200 rules; an unknown field, a newer version or one bad pattern refuses it whole, saying why. An
import shows what the file holds first. Nothing that exists is replaced unless the person picks that, and the
import is one step to undo.

### 6. Cost

Patterns are compiled when a profile or a choice changes, never while painting. Only changed rows are looked at,
with one pass over a line (`RegexSet`) to find which rules are worth running. A line wrapped over several rows is
looked at once, whole, so a word cut by the window's edge is found; lines past 2,000 characters and full-screen
programs are left alone, as before. `tests/highlight_budgets.rs` measures it against the frame budget.

Against the code before this, finding what to colour in a line costs the same for `standard` and `network`, about
half a microsecond, and up to a third more for `log` and `shell`. Two things keep it so. Asking a pattern for its
groups costs several times what finding a match does, so a rule written `look-alike|(wanted)` is only asked on
lines that have the look-alike. And `\b` takes the `regex` crate off its fast way on a line with any letter that
isn't ASCII, which made such a line cost up to a hundred times as much, before this ADR too: those lines are looked
over first without word edges, and only the rules that may match are run. Terminals that share a profile share its
compiled patterns.


### 7. Organisations

| Policy | What it decides |
|---|---|
| `terminal.keyword_highlighting` | As before. Turned off by policy, no host or session can turn it on. |
| `terminal.highlight_profile` | The default profile. Set by policy, every terminal uses it. |
| `terminal.highlight_custom_profiles` | Whether people may have profiles of their own or change built-in ones. |
| `terminal.highlight_import`, `terminal.highlight_export` | Whether profiles may come from, or go to, files. |
| `terminal.highlight_managed_source` | Where the organisation's profiles are: a file, a share or an https address. Only policy sets it. |

Managed profiles are fetched, checked and kept for offline use as managed hosts are, with ids that start with
`managed:`. They are read-only here; a person may duplicate one where profiles of their own are allowed. Turning
custom profiles off hides a person's own without deleting them. The core enforces all of this; the window only
shows it.

### 8. The page

Settings gets a Highlighting page, after Keyboard shortcuts, which takes over the on/off switch from the Terminal
page. Its preview feeds a real `Terminal` to the real `Renderer`, so it can't show something a terminal wouldn't.

## Alternatives

- **Colour the output itself**, by adding escape sequences: it would reach the clipboard, recordings and searches.
- **A regex engine with look-around** (`fancy-regex`): a new dependency, and patterns that can take exponential
  time on hostile output. Built-in rules do without it, with a capture group.
- **Several profiles at once**: which rule wins becomes hard to tell. Duplicating a profile covers the need.
- **Detecting the system to pick a profile**: a guess that changes colours unasked. It can be added on top of this.

## Consequences

- A host that names a profile this computer doesn't have uses the default, and the host editor says the profile is
  deleted rather than changing the host.
- An earlier version of Shellglow that opens hosts using a new id treats it as no highlighting.
- The names of rules in built-in profiles are in English: they are content a person can rename, not words of the
  window.
- The file format is a contract from its first release: a change to it needs a new version number.
