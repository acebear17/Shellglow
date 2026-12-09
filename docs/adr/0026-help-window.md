<!-- SPDX-License-Identifier: GPL-3.0-only -->
# ADR 0026 — A help window, opened where the person is

- **Status:** Accepted (2026-12-07)
- **Date:** 2026-12-07
- **Relates to:** ADR 0004 (#1 budgets), ADR 0007 (R4 keyboard and screen readers, R5 every word translatable), AGENTS.md "UI", "Threading"

## Context
Shellglow had no manual. The maintainer asked for a classic help viewer: a book of numbered chapters and sections on
the left (Contents, Index, Search), the page on the right, opened from a (?) button beside the command palette
and at the page about what is on screen. The window must stay Slint (no webview, no HTML engine), translatable,
themed, usable from the keyboard and with a screen reader, and must not slow down start-up.

## Decision
- **Where it opens.** A (?) button left of "Go to or run…" (tip "Help (F1)") and **F1** in any window open the
  help window at the page about the place in view: the page of the window being worked in; on Settings, the page
  about that page of settings (`settings-<name>`, e.g. Settings › Vault opens `settings-vault`); the host editor
  opens `hosts-add`; the lock screen opens `vault-lock`. The most specific thing open wins: an open dialog
  opens its page (import → `hosts-import`, Add an AI program → `ai-connect`, a server key question →
  `terminal-server-keys`...; `help::dialog_section`), then the host editor, then the tool shown on Tools
  (`tools-<tool>`, table `help::TOOLS`, kept in the Tools page's order by a test) or the server shown on Local
  servers (`servers-<server>`). F1 works on the lock screen too: the help is only words.
  If the window is open it is brought forward and moved to that page; Back goes to where it was.
- **A window of its own** (`HelpWindow` in `ui/help.slint`), with the system's own frame, beside the main one.
  It is made the first time it is asked for, kept (hidden) when closed, and hidden when the main window goes to
  the tray. It follows the main window's look (Theme) and language. **Escape** closes it from anywhere in it,
  also from the Index or
  Search field with words typed: one press, as Escape closes the command palette and Find without clearing them
  first. What was typed stays for the next time.
- **The book** is in `crates/shellglow-ui/help/<language>/<chapter>.md`, one file per chapter, in a small
  markup of our own read by `src/help.rs` (`help/FORMAT.txt`): `#`, `##`, `###` headings with a stable
  `{#id}` make chapters, sections and subsections (numbered by the program); `####` headings, paragraphs, bullet
  and numbered lists, `**bold**`, links to other pages by id, and `@index:` terms. The files are bundled with
  `include_str!`. English is complete; European Portuguese, German and French have the same pages, and any page a
  language lacks is shown in English. Each paragraph is drawn by Slint's own `StyledText` from text we write ourselves with every
  punctuation mark escaped, so nothing in the book can turn into other markup.
- **Finding a page.** Contents: a tree, opened and closed with the mouse or the arrows. Index: every term and
  page title, A to Z, narrowed as a word is typed. Search: pages with every word typed in their title, words or
  index terms (any case, any accents), those with them in the title first. Links in a page are also listed under
  "See also", so they can be reached with Tab.
- **Cost.** Nothing is read at start-up: the window and the book are made on first use, and each language's book
  is read once and kept for the run.

## Tests
`src/help.rs` (markup, numbering, search, index, translation fall-back, every place in the window has a page in
both languages, both languages have the same pages, every link goes somewhere) and `src/tests.rs`
(`the_help_button_opens_help_at_the_page_in_view`, `f1_opens_help_at_the_settings_page_in_view_and_an_open_help_is_reused`,
`help_opens_on_the_lock_screen_at_the_page_about_it`, `the_help_is_moved_through_with_keys_links_the_index_and_search`,
`the_help_follows_the_look_and_language_of_the_window`, `escape_closes_the_help_from_anywhere_in_it_and_keeps_what_was_searched`).

## Consequences
- Every new page or settings page needs a page in the book, in both languages; the tests above refuse a build
  without one.
- The help is written from the code and the ADRs; a change of behaviour needs its page changed with it.
