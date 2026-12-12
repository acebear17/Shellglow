# Fixtures

- `import/`: files from other programs, made up for the tests. No real hosts.
- `highlight/`: made-up output for each highlighting profile (ADR 0038), and beside it a `.marked.txt` with what is
  coloured in it. `SHELLGLOW_UPDATE_FIXTURES=1 cargo test -p shellglow-core highlight` writes the marked ones again:
  read what changed before keeping it. No real hosts.
- Recorded sessions are lists of (wait in ms, bytes), replayed by `session::replay`.
