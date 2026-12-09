<!-- SPDX-License-Identifier: GPL-3.0-only -->
# ADR 0033 — Settings in groups, and keyboard shortcuts a person can change

- **Status:** Accepted (2026-12-09)
- **Date:** 2026-12-09
- **Amends:** ADR 0032 §5 (Assist's four key settings become actions on the Keyboard shortcuts page; their
  policies still apply). ADR 0026 (F1 opens help) is unchanged: F1 is the default of the `app.help` action.
- **Relates to:** ADR 0004 #1 and ADR 0008 #4 (keystroke budgets); ADR 0006 P3 (the organisation's settings win);
  ADR 0021 R5 (accessibility).

## Context
Settings had a flat list of seventeen pages in the schema's order, and keys were checked by hand in several
places (the window, the terminal, the help window, Assist's four settings). The maintainer asked for a grouped
menu and for every shortcut to be listed, changed, taken away and reset in one place, with conflicts and
keys the system keeps said plainly before anything is saved.

## Decision

### 1. The menu comes from one table
`shellglow-ui/src/nav.rs` holds the groups and their pages, in order; the menu, the page numbers, the page
titles and the line under each title all come from it. Group headings are words only: not buttons, not Tab
stops, read as text by a screen reader.

| Group | Pages |
|---|---|
| General | Interface, Terminal, Keyboard shortcuts |
| Connections | Hosts, SSH, File transfer, Port forwarding |
| Tools | Network tools, Local servers |
| Data | History, Session logs |
| Security | Vault, Password managers, AI access, AI Assist |
| App | Updates, About |

- **Labels:** Logs is shown as **Session logs**; History and Hosts keep their names (they are already what
  the sidebar calls them). Assist is shown as **AI Assist** (2026-12-09, ADR 0032), on its menu line and as the
  Keyboard shortcuts group; its page id stays `Assist`, and `nav.rs` stays the menu's one source.
- **Assist** goes in Security after AI access. The request predates ADR 0032; Assist is about what the person's
  AI apps may see and say, as AI access is.
- **Snippets and Keys** (the sidebar pages) have no settings of their own: the Terminal and SSH page lines say so
  and where their keys live, rather than adding empty pages.

### 2. One registry of actions
`shellglow-core/src/shortcuts.rs` lists every action once: an id (`area.verb`), its area, where it works
(window, Terminals page, a focused terminal, only while an Assist suggestion or remark shows, the help window),
an English label and description (translated by the window), and a default for each system. Every key that
starts something goes through it: the window, the terminal, the help window, the palette's and the context
menu's hints, the tooltips of Help, the palette button and Back/Forward. Nothing else checks keys by hand.

- **Per-system defaults** exist in the table; today Windows and Linux have the same ones.
- **Not actions:** the keys that move within a window or a list (Tab, Shift+Tab, the arrows, Enter, Esc,
  Space, Home/End in lists, dialog keys). They are what every program uses and are not rebindable.
- **Out of scope:** chords of several key presses, import/export, per-host bindings.

### 3. What is kept
Only changes are kept, in the `keyboard.shortcuts` setting, a list of `action=keys` lines (`tabs.new=Ctrl+J`;
`tabs.new=` for none). Keys are kept the same on every system (`Super+` for the system key). An action set
back to its default is dropped from the list; with no changes the setting is removed. Unknown actions and
keys that can't be read are skipped and noted in the log, never fatal. The organisation can set the whole
list (then the page says so and nothing can be changed); its older Assist key policies
(`ai_assist.*_key`, `ai_assist.toggle_shortcut`) still apply to their actions. A person's own older Assist key
values are folded into the list the next time it is saved.

### 4. Recording, conflicts, reserved keys
- **Change** opens a recorder: it says what to press, shows the keys live as they are held, and says what
  they would mean before anything is saved. **Esc** cancels and saves nothing; the keyboard goes back to the
  action's row. Its note is a polite live region.
- **Conflict:** the keys belong to another action — the note names it; **Replace** leaves that action with
  none. Resetting an action whose default another has taken asks the same way. **Reset all** asks first.
- **Reserved, refused:** anything with the Windows/Super key; Ctrl+Alt+Delete; Print Screen; Alt+Tab, Alt+F4,
  Alt+Space, Alt+Esc (window switching and the window menu); Ctrl+Esc on Windows; on Linux Ctrl+Alt+F1–F12
  (consoles), Ctrl+Alt+Backspace, Ctrl+Alt+L, Ctrl+Alt+T, Ctrl+Alt+arrows, Alt+F1, Alt+F2, and Alt+F7, Alt+F8,
  Alt+F10 (move, resize and maximise in GNOME, KDE and Xfce). A key that types needs Ctrl or Alt; a kept list
  (the person's or the organisation's) that gives an action a key that types alone has that line skipped and
  noted in the log, like an unknown action.
- **AltGr:** Slint reports the character a key typed and the modifiers, not the physical or base key, so on
  layouts where AltGr is Ctrl+Alt, Ctrl+Alt with a letter that AltGr turns into another character (`@`, `€`,
  `{`…) is seen as that character. Such a shortcut can't be matched by its base letter; recording one shows the
  character it produced. Shellglow doesn't guess the layout.
- **Dialog keys:** inside a dialog with a multi-line field (the paste dialog), Enter adds a line and
  **Ctrl+Enter** confirms. That is a fixed dialog convention, like Esc to cancel, not an action in the registry,
  and it can't be changed.
- **Terminal passthrough, warned:** Ctrl with A–H, K, L, N–S, U–Z, `\ ] _ / [`; Alt with B, F, D, U, L, C,
  T, Y, `.` and Backspace; Ctrl+Left/Right; Shift+Tab; and Enter, Tab, Esc, Backspace, Delete, Insert,
  Home, End, Page Up/Down, the arrows and F2–F12 alone. Ctrl+T and Ctrl+Space are left out: Shellglow has always
  used them. Given to an action, the recorder warns that terminal programs will no longer get them.

### 5. Ctrl+K
The command palette is listed as an action (`app.palette`, Ctrl+K) and can be changed. Because Ctrl+K kills to
the end of the line in shells, a default key that terminal programs use goes to a focused terminal; a key
the person gave an action on purpose is the action's everywhere. So Ctrl+K opens the palette everywhere but in
a focused terminal until the person binds it.

### 6. Licence
The request said GPL-3.0-or-later; the project is and stays **GPL-3.0-only** (ADR 0002 #1, ADR 0007 R2).

## Consequences
- Keys shown anywhere (palette, context menu, tooltips, help) follow the person's changes at once.
- The keystroke path gains a lookup in a small table built once per change; the budgets are unchanged.
- Help chapters "Settings" and "Keyboard shortcuts" describe the groups, the page and the rules, in English and
  European Portuguese.
- Tests: the menu's groups and order, Tab skipping headings, no key settings on other pages, unique ids with
  defaults per system, conflicts and Replace, round trip of only the changes, unknown ids, reset single and all,
  the passthrough warning, Esc cancelling; each was checked to fail when its rule is broken.
