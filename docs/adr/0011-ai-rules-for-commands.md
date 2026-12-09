# ADR 0011 — How rules for commands are read

- **Status:** Accepted
- **Date:** 2026-12-04

## Decision
Company rules for denied commands use `*` for any text and cover the command, each piece of it, and each piece without its first words, so a program that starts another one can't hide it. A rule that can't be read turns AI access off. A question longer than 16 KB or 400 lines is refused, because nobody can check it. Of text an assistant types, only the length is put on record: it may answer a question for a password in any language, and secrets never go to disk. A call that names a saved secret is refused, and the third one turns AI access off. Programs started from outside the system's folders, and commands that read whole folders, are always asked about. When a permission ends, the wider ones decide again; what it refused stays refused.

A snippet run by an AI program (`run_snippet`) has its built-in variables filled the way a person's run fills them: the values are set at the start of the line (`SG_HOST='…'; …`) and the script reads the variable in the form that fits the quotes around the blank (ADR 0029), so no saved name can run as a command in the script. Setting variables is a doubt, so the call asks. A snippet that asks for variables with no suggested answer is refused with a message saying only a person can fill them in: an AI program never supplies them. Snippets turned off by `snippets.enabled` are neither listed to an AI program nor run for it.

## Why
A rule that can be walked around is worse than none, because people rely on it. Rules about commands still can't see everything a permitted program does; the strongest rule is to have every change asked about.

## Other option
Match only the command as typed.
