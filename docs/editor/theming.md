<!-- SPDX-License-Identifier: GPL-3.0-only -->
# The editor's colours

The editor has no colours of its own. `crates/shellglow-editor-ui/ui/colors.slint` works each one out from Shellglow's `Theme`, so dark, light, high contrast and a company's accent colour all reach the text. After the theme changes, the application calls `hub.recolour()`, and the rows are drawn again.

## Tokens

The tokenizer says what a piece of text is (`TokenKind`), never what colour it has.

| Token | Colour from the theme |
|---|---|
| Plain, emphasis | `text` |
| Keyword, tag, heading, section | `accent` (a little darker in the light look, to be readable as words) |
| Function, link, info | `assist-remark-info` (blue) |
| Builtin, variable | Blue mixed with `text` |
| Type, escape | Teal: half `good`, half blue |
| Property, attribute | Teal mixed with `text` |
| String | `good` |
| Number, constant, regex | Orange: half `bad`, half `warn` |
| Comment, punctuation, timestamp | `soft` |
| Operator | Between `text` and `soft` |
| Error, invalid | `bad` |
| Warning | `warn` |

Info, warning, error and timestamp are for logs.

## The rest

| What | Colour from the theme |
|---|---|
| Ground, text, cursor | `ground`, `text`, `accent` |
| Selection | `accent` mixed into `ground`. In high contrast, `accent` itself with `on-accent` text |
| Matches, the current match | `good` mixed into `ground`, and `accent` with `on-accent` text |
| Underlined problems | `bad`, `warn`, blue |
| Added, removed, changed lines | `good`, `bad`, `warn`, mixed into `ground`, with the changed characters stronger |

Colour never says something alone. Compared lines also have `+`, `−` and `~` signs, and problems are also listed in words.

## Contrast

A test (`every_colour_can_be_read_in_every_look` in the demo) measures every token on the ground, and plain text on each tinted line and on the selection. It requires WCAG's 4.5 to 1 in the dark and light looks and 7 to 1 in high contrast. Line numbers need 3 to 1. Coloured tokens on tinted lines are not measured.

## Font and size

Text is in the bundled JetBrains Mono unless `EditorConfig::font_path` names another file. `font_size` is in logical pixels, and `zoom` multiplies it. Rows are drawn at the screen's own density.
