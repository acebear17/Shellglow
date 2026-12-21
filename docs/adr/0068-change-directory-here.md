<!-- SPDX-License-Identifier: GPL-3.0-only -->
# ADR 0068 — Change Directory Here: Shellglow types `cd` for the person

- **Status:** Proposed
- **Date:** 2026-12-21
- **Relates to:** [ADR 0065](0065-local-shells-say-which-folder-they-are-in.md) (whose prompt reports this reads, and
  whose list of alternatives turned typing down for *following* a shell), [ADR 0032](0032-in-terminal-ai-assist.md)
  (which reads the screen the same way), [ADR 0021](0021-amendments-to-the-founding-adrs.md) R15 (who a terminal listens to)

## Context

The pane beside a terminal follows the terminal's folder. People also want the other way: right-click a folder there
and take the shell that already runs, with its history, variables and jobs, to that folder. Nothing but the shell can
change its own folder, so Shellglow must type into it. ADR 0065 turned typing down for following, which happens at
every prompt without anybody asking; here the person asks, once, for one folder.

Typing is dangerous in two ways. A folder's name is text from wherever the files are, and a shell reads what is typed
as a command. And the terminal may not be at a prompt at all: a program may run, a password may be asked for, or the
person may have half a command on the line.

## Decisions

1. **Only the terminal the pane is beside, only when the person picks the folder.** The pane is tied to the terminal
   by its id. The line goes to that one terminal, never through what sends typing to several panes, and is sent in
   the same step that checks the AI program that may hold it (ADR 0021 R15): none must. A view, a terminal that only
   shows, or one that isn't connected gets nothing. Scripts, MCP and AI programs have no way to it.
2. **The name only goes inside quotes the shell reads as plain text.** Each kind of shell gets its own line:

   | Shell | Line |
   |---|---|
   | sh, Bash, Zsh, Ksh, Dash | `cd '…'`, a `'` given as `'\''` |
   | Fish | `cd '…'`, `\` and `'` escaped |
   | PowerShell 5 and 7 | `Set-Location -LiteralPath '…'`, each of PowerShell's five single quotes doubled |
   | Command Prompt | `cd /d "…"`; a name with `%` or `!` refused (Command Prompt expands them in quotes) |
   | Git Bash and other MSYS2 or Cygwin shells | as sh, with the Windows path (`C:/…`) |
   | Any other, or a server's shell that isn't known | `cd '…'` when the name has none of `' \ !` and PowerShell's single quotes, else `cd "…"` when it has none of `" $ \` \ !` and PowerShell's double quotes, else refused |

   A name with a control character is never typed. A network path (`//server/share`) is never looked at or typed,
   as in ADR 0065. A Windows server's folder (`/C:/…`) is refused: its shell may be Command Prompt or PowerShell, which
   need different lines. Where the terminal asked for pastes to be marked (and `terminal.bracketed_paste` allows it), the
   line goes as a paste, so no letter is taken for a key of the line editor's.
3. **The shell is known from what Shellglow started, or from the server.** Here, from the program a local shell
   runs. Over SSH, a command on the same connection reads `/proc/<pid>/stat` of the terminal's shell, as the pane
   already reads its folder: its name and whether it has the terminal to itself. More than one shell on the
   connection, or a server without `/proc`, tells nothing, and the shell counts as unknown.
4. **It runs only where it can be seen to wait at an empty prompt.** Any of these is enough, with nothing typed on
   the line since:
   - the shell said its folder with its code (ADR 0065), which it does only at a prompt;
   - the shell marked its prompt (OSC 133;B), and no command is marked as running;
   - the system says the shell has its terminal to itself (on Linux and macOS the terminal's process group in front is
     the shell's; on a Linux server, the same from `/proc`), output has stopped for 150 ms, and the line ends as a
     prompt does (`$ `, `# `, `% `, `> `, `❯ `) with nothing after it and isn't a continuation prompt (`> `).

   Never while a program the shell started runs in front, a full-screen program is open, a password is asked for
   (as Assist tells it, ADR 0032), the host is still typing what it types when it connects, or something the person
   typed may be on the line (Shellglow follows Enter and Ctrl+C; anything else counts as typed). Nothing is
   interrupted or cleared.
5. **Otherwise nothing is typed, and the person chooses.** A message says why. Where the line looks like an empty
   prompt but nothing shows it is one, it offers to type the command without its Enter, for the person to read and
   send; otherwise it offers to copy the command. Both are checked again when chosen.
6. **No new setting, policy key or change to the shell.** It works with **Follow terminal folder** on or off; with it
   off, the shells of decision 1 of ADR 0065 aren't asked to say their folder, so on Windows only the offers of
   decision 5 remain unless the shell marks its prompts. What is typed is in the shell's history, as if the person had
   typed it.

## Consequences

- The pane's folder and the shell's can be brought together either way. With following on, the pane follows the new
  folder as it follows any `cd`.
- A program that prints OSC 133;B can pass for a prompt. What it would receive is the line for the folder the person
  chose, nothing else; over SSH, a Linux server's answer that a program runs outranks such a mark.
- A server whose shell isn't known refuses a few names (a backslash, `!`), and Command Prompt names with `%` or `!`.
  The person changes folder by hand there.
- macOS shells and Linux shells in the Flatpak, without prompt marks, rest on decision 4's third way or, in the
  Flatpak, only on decision 5.
- A shell without job control runs what it starts in its own process group, so the system can't tell it is busy; the
  quiet screen and the prompt's looks are then all that is checked.

## Checked

On Windows 11 (x64, debug): Windows PowerShell 5.1, Command Prompt and Git Bash change to a folder named
`a b é 日本 $(id) \`x\` & ; 'q' [1] {c,d} ~` in the shell that runs, and the next command runs there; a running command
gets nothing (`the_shells_of_this_computer_change_folder_for_the_person`). The other shells and systems are covered by
unit tests of the lines and of decision 4 only.

## Alternatives

| Option | Why not |
|---|---|
| Open a new terminal in the folder | Loses the shell's history, variables and jobs, which is the point |
| Type the line whatever the terminal shows | Lands in running programs, password prompts and half-typed commands |
| Clear the line first (Ctrl+U, Ctrl+C) | Throws the person's typing away, and Ctrl+C stops what runs |
| A helper on the server, or a change to the person's profile | Neither is ours to install (ADR 0032, ADR 0065) |
| One quoting for every shell | No quoting reads the same in all of them for every name; PowerShell ends single quotes at `’` |
