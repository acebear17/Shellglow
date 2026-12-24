<!-- SPDX-License-Identifier: GPL-3.0-only -->
# ADR 0065 — Local shells say which folder they are in

- **Status:** Accepted
- **Date:** 2026-12-16
- **Amended:** 2026-12-22 — the person can have a terminal's shell taken to a folder (*Change Directory Here*).
- **Relates to:** [ADR 0032](0032-in-terminal-ai-assist.md) (which keeps shell-integration scripts out of remote
  shells; that stays)

## Context

The pane beside a terminal shows a server's files and follows the terminal's folder. Beside a shell of this computer it
can show this computer's files, but it can follow only a shell that says where it is (OSC 7 or OSC 9;9, which the
terminal already reads). Over SSH, Shellglow asks the server when the shell says nothing. On this computer there is
nobody to ask on Windows, and the shells there say nothing by default:

- PowerShell doesn't change its process's folder on `cd`, so even reading the process would give the wrong answer.
- Command Prompt and Git Bash do, but reading another process's folder on Windows needs unsafe calls into undocumented
  structures.

## Decisions

1. **Shellglow asks the shells it starts itself to say their folder at each prompt.** Only those it knows, only in the
   tab it opens, and only through how the program is started. No file of the person's is read or changed.

   | Shell | How |
   |---|---|
   | PowerShell 5 and 7 | `-NoExit -Command` with a fixed line that wraps the `prompt` function after the profile has run: the person's own prompt first, then the folder |
   | Command Prompt | the `PROMPT` variable: the folder with `$P`, then the person's own `PROMPT`, or `$P$G` |
   | Git Bash | the `PROMPT_COMMAND` variable: the person's own, then the folder as Windows writes it, looked up only when it changed: that starts a process, about 70 ms at each prompt |

   In PowerShell and Git Bash the person's own part runs first, so it still sees how the last command ended.

2. **On Linux nothing is added.** Shellglow reads `/proc/<pid>/cwd` of the shell it started, which is the person's own
   process. Bash, Zsh, Fish and other shells known to change it on `cd` are read this way, and what their
   terminal says isn't used while they run. PowerShell on Linux gets the line of decision 1. Any other shell is followed
   when it says its folder: Nushell, for one, does, and its process stays where it started.
3. **Only the shell itself is believed.** Anything shown in a terminal can send the usual sequences (OSC 7, OSC 9;9), a
   server reached from the local shell included. So each start of a shell of decision 1 gets a random code of 128 bits,
   in the variable `SHELLGLOW_TAB_CODE` (for Command Prompt, in `PROMPT`), and the shell says its folder as
   `OSC 1337;ShellglowFolder=code;folder`. A folder without the code is ignored there, for the pane, for the folder kept
   with the open tabs and for AI Assist. Shells that Shellglow doesn't know, and those with arguments of the person's
   own, are still followed by the usual sequences.

   Whoever says it, a folder counts only when it is a full path on a drive of this computer and exists. On Windows a
   network path is never looked at, because looking would sign in to whichever computer it names; nor is a device's
   name. The folder kept with the open tabs is checked the same way before a shell starts there.
4. **Apart from the code, what is added is fixed text.** Nothing from a host, a setting or a path is put in it.
5. **A shell started with arguments or a command of the person's own is left alone.** So are scripts and the programs
   Shellglow runs for other features.
6. **It goes with "Follow terminal folder".** With `sftp.follow_terminal` off when the tab opens,
   nothing is added, and the pane stays in the folder the shell started in. No new setting or policy key.
7. **WSL waits.** Its files would need `\\wsl.localhost\…`, which decision 3 refuses as a network path, so it needs a
   design of its own.

## Consequences

- The pane follows `cd` in local shells as it does over SSH. AI Assist also learns the folder of these shells
  (ADR 0032 already gives it the folder a shell reports).
- If a profile or startup file sets `PROMPT_COMMAND` afresh, or replaces the PowerShell prompt later, the pane stays
  where it is. Nothing else breaks.
- Command-line records of the computer show the added PowerShell line. Where PowerShell is restricted and refuses it,
  the shell still opens as before.
- The code keeps out what only writes to the terminal. A program running on this computer as the person can read it, and
  could do far more than move a pane. `ssh` doesn't send the variable on unless it is set to send all of them.
- A shell started inside one of these isn't followed by what it says on its own; the pane waits for the first shell.
- Programs started from Command Prompt inherit its `PROMPT`, so a batch file with echo on writes the sequence into its
  output too.

## Checked

On Windows 11: Windows PowerShell 5.1, Command Prompt and Git Bash are followed after `cd`, into a folder with spaces
and an accent in its name. PowerShell keeps a customised prompt, which still sees how the last command ended, in
constrained language mode too, and says nothing for a place that isn't a folder (`Env:`). On Ubuntu: Bash is followed.
In each, text shown in the terminal that names another folder doesn't move the pane. PowerShell 7 is covered by the
tests on GitHub's Windows computers. Zsh and Fish haven't been tried.

## Alternatives

| Option | Why not |
|---|---|
| Ask people to change their own profile | Works today for whoever does, but most never will |
| Add the lines to the person's profile files | Changes files that aren't Shellglow's, and every other terminal with them |
| Read the process's folder on Windows | Wrong for PowerShell, and needs unsafe calls into undocumented structures |
| Type a command into the shell | Shows up in the terminal and in its history, and may land in a running program |

## Amended 2026-12-22: Change Directory Here

A folder in the pane beside a terminal, local or over SSH, has *Change Directory Here* in its menu. It needs one of the
alternatives above: typing a command into the shell. That stays rejected for following a shell all the time. For one
folder, when the person asks for it:

1. **The command is typed into the shell**, as only the shell can change its own folder. It shows in the terminal and in
   its history like anything the person types, and goes to that terminal alone, also while typing goes to several.
2. **It runs only where the system and the screen both show that the shell waits for a command.** The system says that
   the shell the terminal was opened with alone reads what is typed: one that was started in it may be running a script.
   The screen shows an empty prompt: that shell's standard one, one whose start and end it marks (OSC 133), or one that
   ends as prompts do. Zsh marks its prompts by itself from version 5.10 on, but the end only behind what it put on the
   line, such as the command that `!!` stands for: so there a marked prompt has to end as prompts do too. For the last
   two, the terminal is also set as a line editor needs it: it hands on each key as it is and shows none itself. Shells
   leave it otherwise for their own questions, whether for a line or for one key, except for a few (`read -e` in Bash
   and yash, `vared`, `select` and `correct` in Zsh, `read -n` in mksh after `stty -echo`). Such a question can't be
   told from a prompt that looks the same, nor can one that is to the letter the shell's standard prompt: these get the
   command for an answer. Where the system doesn't say how it is set, as for Git Bash, a marked prompt counts as it is,
   and for the last the shell's request to have pastes marked counts instead. PowerShell, Command Prompt, Ksh, Nushell
   and Fish leave it set as for a command whenever they ask, so there only the first two prompts count. The standard one
   may have the names of environments before it, such as Python's, but not in Ksh or in a shell without a line editor,
   where a question can look the same.
   A prompt for a further line of a command doesn't count. It is known by its usual text (`>`, `quote>`), also behind
   what a theme puts there or the signs that Bash has for the mode of its keys, by the backslash that the line above
   ends in, by the last row of a prompt of several rows without the others above it (`└> `), by its own mark (`k=s`) or,
   where only the first prompt is marked, by an Enter, a line break or a lower row after that one. Where a shell marks
   none, one that a person or a theme gave it can't be told otherwise if it ends as prompts do, nor can the usual one
   behind a text for that mode that a person chose, nor any of theirs that is marked just like the first prompt. There
   the command becomes part of the one that was begun (decision 5 says what that means for the folder's name). Nushell
   marks its own unless it is told not to. Fish marks where its prompt starts from version 4 on, so one that ends as
   prompts do counts there, and where it ends from 4.3 on. Its own mark says that it takes clicks there, as the one of
   kitty's script for older versions does; a plain one that a person added there doesn't count. Fish marks its questions
   too: the marks also say when a command runs that may ask, but not that a start file or a key's binding does.
   PowerShell can also hand what is typed to another computer or program (`Enter-PSSession`, `Enter-PSHostProcess`), and
   reads it alone all the same. Only the name in brackets that it puts before the other's prompt says so, and there the
   command is only offered.
3. **What the person typed is never typed over.** It counts until they press Enter or Ctrl+C, whatever the terminal
   shows, as anything can draw over it. When the command isn't run, a message says why. Where the line looks like an
   empty prompt, and the system doesn't say that another program reads it instead of a shell, the message offers to type
   the command without its Enter. In most other cases it offers to copy it.
4. **Which programs read in a terminal is asked of the system, never of the terminal.** On Linux that is `/proc`, for a
   server with one command that only reads, over the connection it has. On macOS the system has calls for it. On
   Windows each running program is asked which program runs its console. Microsoft's headers have that question
   (`ProcessOwnerInformation`) but don't describe it, so its answer counts only while it names a program that Shellglow
   itself started. Where nothing can be told, as in the Flatpak or on servers without `/proc`, nothing runs by itself.
5. **A folder's name is only ever text to the shell that reads the line.** Each kind of shell gets it in its own quotes
   or, where shells read bytes and a letter is beyond ASCII and where no quotes hold it, with every character but the
   plainest by its number (in Fish only those that need it). In a line that runs by itself it is text even if that line
   comes into a quote that is still open. So what does more outside of quotes than make words goes by its number there
   too. PowerShell gets a `` ` `` before most of that instead. A blank stands outside of the quotes in sh, its kin and
   Fish, and in Nushell it has its number, as after `msg='` a second word would be a command. If the command that was
   begun runs what it gets or calculates with it, part of a name can run all the same. Bash, Zsh and Ksh have a form for
   numbers (`$'…'`) that is still text where an open quote or a here-document goes to a shell or has its words run
   (`ssh web "`, `sh <<EOF`, `env "A=`), though not in everything (`$((`). sh's smaller kin, csh and PowerShell have
   none like it. Another shell may read the line, as one may have been started inside the first, or the person may paste
   it somewhere else. Where that can be, the name goes in quotes that all of them read alike or, where there are none,
   by its numbers as the first shell reads them: another makes an error of those or goes elsewhere, but runs nothing of
   the name. A macro that is being recorded keeps it like that too. Another shell that it is played in may not know the
   command, as with anything else that was typed. On Windows, PowerShell and Command Prompt know no numbers that other
   shells read too: what is copied there or kept in a macro has letters beyond ASCII as they are, for shells that read
   UTF-8. A line editor with vi's keys may wait for commands of its own instead of text, and nothing shows which. The
   shell is to stay where it is then. So where sh or one of its kin alone reads the line, the quotes begin after the
   first `/`, which starts a search there that takes the rest of the line. Every name has them, as a search for a plain
   one would bring back an older command. In Ksh `cd` starts text there instead, and so do some drives' letters in Git
   Bash: the rest is then read as a path, and ends in a `/`, as only a folder's can. The line goes in as a marked paste
   only in shells that ask for that themselves: the others take the marks for keys, and a program that was cut off may
   have left them on. So do Bash before 4.4 and Zsh before 5.1, and nothing tells them from later versions: there the
   line comes to nothing then, and the shell stays where it is. In a shell that doesn't ask, letters that the person has
   bound to something else (`jk` for Escape) do that in a name too, as in all that is typed. A name that can't be
   written this way is refused, and so is one with a control character or anything else that ends a line. So are paths
   that name another computer (`//server/share`), as a shell that went there would sign in to it, and the shells of
   Windows servers, which can't be told apart. So is a line that a line editor may cut off, as the shell then waits in
   an open quote: one of more than 1022 characters in sh, Dash, mksh, yash and BusyBox's ash, as many as BusyBox's
   keeps, and one of more than 767 in Ksh, whose editor keeps 1021 with vi's keys, its prompt among them. The person can
   also write the pane's path themselves. Where one on a server goes up (`..`) or starts in their home folder, the
   server says which folder that is, and the line names that one: a shell takes a `..` back from the text alone, also
   after a link to somewhere else.

| Option for Windows | Why not |
|---|---|
| A job object around each shell | Changes how every local shell starts, and counts programs that have windows of their own |
| `AttachConsole` and `GetConsoleProcessList` | A program is in one console at a time, so every question takes a helper program |
| Only which program started which | Git Bash starts its programs through others, ids are used again, and programs with windows of their own count |
