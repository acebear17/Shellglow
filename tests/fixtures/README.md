# Fixtures

- `import/`: files from other programs, made up for the tests. No real hosts.
- `highlight/`: made-up output for each highlighting profile (ADR 0054), and beside it a `.marked.txt` with what is
  coloured in it. `SHELLGLOW_UPDATE_FIXTURES=1 cargo test -p shellglow-core highlight` writes the marked ones again:
  read what changed before keeping it. No real hosts.
- `rdp/keyboards.txt`: what the keys of a US, a German and a Portuguese keyboard type, and what of it arrived in a
  session on xrdp 0.10.1 when each character was sent with Shift still held there. Characters only.
- `release/files-<version>.txt`: the files a release publishes, as `scripts/release/assets.py` lists them (its tests
  check that they agree), for the updater's tests to choose from.
- Recorded sessions are lists of (wait in ms, bytes), replayed by `session::replay`.
