<!-- SPDX-License-Identifier: GPL-3.0-only -->
# How large a document can be

What the editor does with large documents, measured, and where it stops. Measure again with:

```sh
cargo test --release -p shellglow-editor-ui --test limits -- --nocapture --test-threads=1
```

The numbers are from 2026-12-12, on Windows 11 with an AMD Ryzen 7 9800X3D, a fast desktop processor. An ordinary laptop will be slower. Two numbers are the median and the 95th percentile. They cover the session and the drawing of rows, through the same code a window uses, but not the last step of putting the window on screen. A frame at 120 Hz is 8.3 ms.

The benchmark fails when the median for typing, scrolling, undo or redo is over a frame, except for the wrapped 10 MB line below. CI doesn't run it in a release build.

## Measured

| Document | Open to first rows | Longest the window is held up | A key | A page | Jump to the end | Memory |
|---|---|---|---|---|---|---|
| 1 MB, Lua | 16 ms | 7.1 ms | 0.39 / 2.2 ms | 0.95 / 2.2 ms | 1.4 ms | 5 MB |
| 10 MB, Lua | 100 ms | 6.4 ms | 1.8 / 2.9 ms | 0.98 / 1.9 ms | 1.4 ms | 18 MB |
| 100 MB, Lua (reduced) | 0.9 s | 5.2 ms | 0.32 / 0.77 ms | 0.80 / 0.85 ms | 0.78 ms | 122 MB |
| 1,000,000 lines | 177 ms | 3.9 ms | 3.1 / 4.8 ms | 0.93 / 5.1 ms | 2.1 ms | 24 MB |

| One long line | Open | A key at the start | A key at the end | A key, wrapped |
|---|---|---|---|---|
| 1 MB | 5.6 ms | 1.8 / 5.5 ms | 0.60 / 1.8 ms | 5.0 / 8.0 ms |
| 10 MB | 53 ms | 6.3 / 16 ms | 5.9 / 7.8 ms | **29 / 43 ms** |

A 10 MB line that is wrapped takes three to four frames a key. That is over the budget, and known.

| In a 10 MB document | Time |
|---|---|
| Select all, copy all, cut all | 1.5 ms, 8.6 ms, 25 ms |
| Paste 10 MB | 33 ms |
| Undo the paste, undo the cut | 14 ms, 16 ms |
| Each of 1,000 undos, redos | 0.41 ms, 0.43 ms |

Copying, cutting or pasting 10 MB at once also takes more than a frame.

| Document | Find all, plain | Find all, regular expression | Longest the window is held up | Replace all |
|---|---|---|---|---|
| 1 MB | 2.4 ms | 3.5 ms | 1.7 ms | 4.1 ms |
| 10 MB | 11 ms | 9.1 ms | 1.4 ms | 14 ms |
| 100 MB | 61 ms (stopped at 200,000) | 77 ms | 0.70 ms | 155 ms |

Colouring 10 MB of Lua: the first 60 rows take 0.20 ms. All of it takes 360 ms of work, which the window does in small steps.

| Comparing, 1 line in 100 changed | Time | A row step |
|---|---|---|
| 10,000 lines | 3.1 ms | 2.0 / 2.4 ms |
| 100,000 lines | 41 ms | 2.0 / 2.4 ms |
| 1,000,000 lines | 0.6 s, then shown as one large change | 0.37 / 0.58 ms |

## Limits

Those marked * are settings in `EditorConfig` or `DiffOptions`.

| What | Limit | Past it |
|---|---|---|
| Full features * | 16 MB | Reduced: no colours, wrapping, folding or suggestions. The person is told |
| Editing * | 128 MB | Read-only. Reading and searching go on |
| Opening as text * | 512 MB | The hex viewer is offered, which has no limit |
| Colouring a line * | 10,000 characters | The rest of the line is plain |
| Reading on to where a line's comment or string ends | 200,000 characters | The next line is coloured as if the long one had opened and closed nothing |
| Undo * | 10,000 steps or 256 MB | The oldest are forgotten |
| Matches listed | 200,000 | "More than 200,000" |
| Replace all | 2,000,000 matches, or 256 MB put in | Nothing is replaced, and the person is told |
| Search pattern | 64 KB | Refused |
| Finding the other bracket | 200,000 characters | Not shown |
| Comparing * | 200,000 lines a side, or 2 seconds | A coarser comparison, which says so |
| Changed characters within a line * | 2,000 characters | The whole line is marked |
| Panel | 1,000 lines shown | "and more" |
| API catalog | 8 MB | Refused |

## Known gaps

- A regular expression match longer than 1 MB may be missed in a large document.
- In a regular expression, `\n` matches LF only. In a plain search a line break matches any kind.
- Scripts and styles inside HTML are not coloured as such, and only the first heredoc started on a line is.
- A `.conf` file of no known kind is plain text.
- The types in an API catalog are read but not used for completion.
- There is no right-to-left layout: such text can be edited but is drawn left to right.
- To a screen reader the text is one field holding the current line, not a document to move about in.
