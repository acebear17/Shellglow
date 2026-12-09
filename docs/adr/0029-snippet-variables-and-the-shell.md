<!-- SPDX-License-Identifier: GPL-3.0-only -->
# ADR 0029 — Snippet variables and the server's shell

- **Status:** Accepted (2026-12-08); amended after later reviews: any known value that isn't host-like is refused in every context, and the allowlist is removed
- **Date:** 2026-12-08
- **Relates to:** ADR 0011 (AI rules for commands, `run_snippet`), AGENTS.md "MCP and AI access"

## Context
A snippet's built-in variables (`{{host}}`, `{{address}}`, `{{user}}`, `{{hostname}}`, `{{uptime}}`) are set in
front of the script (`SG_HOST=web-1; …`) and read in it. Reading them as `"$SG_HOST"` everywhere was wrong
inside the script's own quotes: in double quotes (`echo "on {{host}}"`) it ended up unquoted, so the value was
split and globbed; in single quotes (`awk '/{{host}}/'`) it was printed literally. The other variables are
answered by the person, and the question was whether to quote those answers.

## Decision
- **Read to fit the quotes.** Shellglow reads the plain text before each built-in blank as a POSIX shell would
  (quotes, backslashes, `$'…'`, `$(…)`, backquotes, comments, here-documents) and writes the variable to fit:
  outside quotes `"$SG_HOST"`; inside double quotes or an unquoted here-document `${SG_HOST}`; inside single
  quotes `'"$SG_HOST"'` (close, read, reopen); inside `$'…'` `'"$SG_HOST"$'`. In every form the value is text,
  never code, to the script's shell. Tested in a real `sh` in each form, plain, piped to `sh`, in `[` and inside
  `sh -c`.
- **Only host-like values, anywhere** (amended after review). Built-ins only put in a saved name, address or user made of ASCII letters, digits and
  `. _ : @ -` (not starting with `-`, not empty), and `%` only after a `:` (an IPv6 zone, `fe80::1%eth0`).
  Anything else is refused, wherever the blank is in the script, the script's own plain words included. A value
  in quotes, a here-document, `$(…)`, backquotes, a subshell or arithmetic is often a script for another program
  (`sh -c "…"`, `awk '…'`, `ssh host '…'`, `sudo bash <<EOF`) that reads it again, and so is a plain word handed
  to a program that reads its words again (`eval`, `ssh`, `sudo sh -c`, `source`, `printf -v`, `test -v`, a pipe
  to `sh`…). An earlier amendment (after the fourth and fifth audits) let other values through as plain words of
  commands on an allowlist of programs that keep their words as text; each audit found another way such a
  program, or the reader's guess of which program runs, could read the value again, so the allowlist was
  removed. The refusal says that the saved name, address or user has characters that can't go safely into a
  script, and to rename the host or type the value into the snippet. Every host-like value is one word to a
  shell as it is, so it is set unquoted in front (`SG_HOST=web-1;`). Values the server's own shell reads
  (`$(hostname)`, `$(id -un)`, the address, uptime) are the server's and are allowed anywhere. A quoted
  here-document (`<<'EOF'`) fills nothing in, so a built-in there is refused.
- **What the reader knows** (S4). `<<<` is a here-string, not a here-document; `<<` inside `$((…))` or `((…))`
  is a shift; `{` and `}` don't start a word, so `#` after them is no comment. A `case` inside `$(…)`, backquotes
  or a subshell has `pat)` this reader can't tell from the closing `)`: any built-in after it is refused. The
  reader doesn't follow quotes or commands inside `$((…))` or `((…))` (a shell does: `$(( $(echo "))'") ))`),
  so a `'`, `"`, backquote or `$(` there makes it unsure, and any built-in after it is refused the same way.
- **An unknown address** (S5) is read on the server as the address its default route goes out from
  (`ip route get 1.1.1.1 2>/dev/null | sed -n 's/.* src \([^ ]*\).*/\1/p'`, Linux; nothing is sent), else its
  first address (`hostname -I | cut -d' ' -f1`, asked only when `uname -s` says `Linux`: elsewhere `-I` can
  mean something else; amended after the fifth audit), else its host name (both fail silently on BSD and macOS).
  `hostname -I` lists addresses in no useful order (a container bridge may come first). Plain POSIX shell and
  `sed`. An address is wanted; a name is the next best thing that is never empty.
- **A person's run and an AI program's run differ in two values** (S6). A person's run fills `{{address}}` and
  `{{user}}` from the connection it signed in with (`c.target()`). An AI program's `run_snippet` is planned, and
  shown to the person for approval, before any connection, and the gate only has the saved host (`HostInfo`, no
  user): the approved text must be the text that runs. So it uses the saved address and leaves `{{user}}` to the
  server's shell (`$(id -un)`), which reads the user actually signed in.
- **POSIX shells only, not exported.** The prefix is plain `NAME=value;` assignments: they need sh, bash or
  zsh. On a host whose detected system is Windows or a network device (`snippets::not_posix`) a snippet using a
  built-in is refused with a clear message. The system is detected once, at the first connection, with
  `uname -a; cat /etc/os-release` (`hosts::OS_PROBE`; amended after the fourth audit: no redirection, which
  made a file `\dev\null` in a Windows shell, and `;`, which PowerShell 5 takes, unlike `||`), reading both
  outputs and accepting the error noise: `ID=` from os-release names the system; else the kernel's name, the
  first word of `uname -a` (never the rest of the line, where a host named `windows-build` would mislead), with
  `MINGW…`, `MSYS…`, `CYGWIN…` and `Windows_NT` read as `windows`; each line's first word is looked at in turn,
  so what the server prints as it starts (a greeting, the last sign-in) before `uname`'s line doesn't hide it
  (amended after the fifth audit); else a network device's own words: Cisco only by `Cisco IOS`, `IOS-XE`,
  `NX-OS` and the like, or `Cisco` as a word of its own (`by Cisco Systems, Inc.`), never inside a host's name
  such as `cisco-gw`; else `cmd` and PowerShell say on their error output that
  they don't know `uname`, which is recorded as `windows` (S3). The variables are not exported: `sudo` resets the environment
  anyway, and exporting would hand them to every program the script (or, typed in a terminal, the session)
  starts. A child shell doesn't see them; text handed to it on its command line does.
- **A person's answers go in as typed** (`Quote::None` in every production caller). People answer with flags
  and paths, and it is their own input on their own session. An AI program never supplies answers: `run_snippet`
  passes none, and a snippet with an unanswered variable is refused for it (ADR 0011). The help says "what you
  type is put in exactly as typed".

## Consequences
A snippet using `{{host}}`, `{{address}}` or `{{user}}` refuses to run on a host whose saved name, address or
user has spaces or other symbols (`web 1`), even as `echo {{host}}`; the message says to rename the host or type
the value into the snippet. Plain host names keep working everywhere. The reader no longer needs to tell which
program a word goes to, only where the quotes are.
fish, csh and PowerShell users can't use the built-ins.
