<!-- SPDX-License-Identifier: GPL-3.0-only -->
# ADR 0059 — One memory limit for all scrollback, with old lines kept compactly

- **Status:** Accepted
- **Date:** 2026-12-13
- **Relates to:** ADR 0004 #1 (budgets), ADR 0008 #4 (100,000 lines scroll smoothly), issue #95

## Context

Each terminal keeps up to 100,000 lines (`terminal.scrollback_lines`, up to 1,000,000). `alacritty_terminal` keeps every line as a full row of cells, 24 bytes each, whatever text is in it. Measured, with lines of about 65 characters:

| Columns | Lines | Private memory |
|---|---|---|
| 80 | 100,000 | 197 MB |
| 160 | 100,000 | 388 MB, for 6.5 MB of text |
| 220 | 100,000 | 543 MB |
| 160 | 1,000,000 | 3.8 GB |

The memory is given back when the terminal closes. Nothing limits the total: ten full terminals of 160 columns would take about 3.9 GB.

The maintainer asked for both a shared limit and compact storage: near the limit, older lines are compacted instead of dropped.

## Decisions

### D1 — One limit for all terminals, 1 GB

The scrollback of every terminal in the process counts towards one limit. At 95% of it (0.95 GB) compacting starts, and goes on until the total is under 85%, so that it doesn't start again at every line. Below 95% nothing changes: terminals work exactly as they do now.

### D2 — Which lines first

1. Terminals that aren't on screen, the one shown longest ago first, oldest lines first.
2. Then terminals on screen, oldest lines first. The lines in view stay expanded.

The newest 5,000 lines of every terminal stay as they are. Only when compacting all the others leaves the total over 95% are newer lines compacted too, down to the newest 500, in the same order: compacting loses nothing, dropping (D5) does.

### D3 — What a compacted line is

Blocks of about 1,000 whole lines (a wrapped line is one line): the text as UTF-8, and runs of colours and attributes beside it, with links and combining characters. Nothing is lost: expanding a block gives the same cells. Blocks stay in memory only, and go when the terminal closes or its scrollback is cleared.

Estimated, not measured: 100,000 lines of 65 characters take about 10 MB when plainly coloured, instead of 388 MB.

### D4 — `Terminal` hides it

`alacritty_terminal` keeps the recent lines and isn't forked. Blocks sit in front of them in `shellglow-core`, and the interface of `Terminal` stays the same: scrolling, finding, selecting, copying, highlighting and what AI access may read go over both parts. Blocks that are looked at are expanded for as long as they are in view, with the next ones either way. Lines are kept unwrapped, so a new width costs a compacted block nothing until it is shown.

### D5 — Dropping is the last resort

Only when everything D2 allows is compacted and the total is still over the limit are the oldest blocks dropped, in the order of D2. Scrolled to its oldest line, the terminal then says that older lines were let go to save memory.

### D6 — A setting

`terminal.scrollback_memory_mb` (whole number, default 1024, from 128 to 65536, enforceable and recommendable), beside the number of lines. `terminal.scrollback_lines` keeps its default and its meaning: the most lines a terminal keeps.

### D7 — Never in the way

Compacting runs in steps that hold a terminal for less than 8 ms, away from the UI thread. Output that arrives meanwhile waits for one step at most.

## Alternatives

| Alternative | Why not |
|---|---|
| A limit that only drops lines | Simple, but people lose history while most of the memory holds blanks. |
| Compact every line once it is old, with no limit | Saves more, but every terminal pays for expanding, also where memory is no problem. |
| A lower default number of lines | Everyone keeps less, and who raises it still pays in full. |
| Keep old lines in a file | Puts terminal output, which can hold secrets, on the disk. |
| Fork `alacritty_terminal` | A fork to keep up with for a change that fits in front of it. |

## How it would be checked

- Through `Terminal`: with blocks compacted, the text, colours, links, search results, selection, copy and wrapping after a resize are the same as without, on the recorded fixtures and on random output.
- Ten terminals of 160 columns with 100,000 lines each stay under the limit, and no line is dropped.
- Scrolling 100,000 lines with compacted blocks stays within a frame (p95), and the other budgets stay within 5%.

## Limits

- The total is counted from the size of the rows, not asked of the system, so it is close but not exact. Links and combining characters count only once their lines are compacted.
- A single line that wraps over more than 4,000 rows is cut into blocks. At the width it was printed at, nothing shows; after a new width, blanks can show where it was cut, and finding doesn't match across the cut.
- The newest 500 lines of each terminal always stay. With very many terminals and a low limit, the total can pass it.
