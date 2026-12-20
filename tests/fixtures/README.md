# Fixtures

- `import/`: files from other programs, made up for the tests. No real hosts.
- `highlight/`: made-up output for each highlighting profile (ADR 0054), and beside it a `.marked.txt` with what is
  coloured in it. `SHELLGLOW_UPDATE_FIXTURES=1 cargo test -p shellglow-core highlight` writes the marked ones again:
  read what changed before keeping it. No real hosts.
- `release/files-<version>.txt`: the files a release publishes, as `scripts/release/assets.py` lists them (its tests
  check that they agree), for the updater's tests to choose from.
- Recorded sessions are lists of (wait in ms, bytes), replayed by `session::replay`.
