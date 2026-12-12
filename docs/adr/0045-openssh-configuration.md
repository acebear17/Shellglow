<!-- SPDX-License-Identifier: GPL-3.0-only -->
# ADR 0045 — Reading and resolving OpenSSH configurations

- **Status:** Accepted (2026-12-12)
- **Date:** 2026-12-11
- **Relates to:** ADR 0004 (policy, budgets), ADR 0046, AGENTS.md "Policy", "Performance"

## Context

The importer read one text with its own approximation of OpenSSH's rules. It followed no `Include`, resolved no `Match`, couldn't say where a value came from, and dropped much of what it didn't know. People with a real `~/.ssh/config` had to repair the result by hand. A configuration is also untrusted input that can name programs to run and files to read.

## Decision

- **One engine.** `shellglow_core::openssh` reads and resolves configurations for import, the live host list and inspection. It follows `readconf.c`: first value wins, the listed directives add up, `Host` patterns are case-sensitive, and a final pass is made for `Match final`.
- **Reading runs nothing.** No program, DNS lookup or network access. `Match exec`, `localnetwork` and `version` are never evaluated; their blocks stay inactive, even when negated, and are reported.
- **Parsed is not supported.** A catalogue gives every directive one support level. The documented matrix is generated from it and a test keeps them equal.
- **Where `Include` may lead.** For the person's own file: `~/.ssh` and the system SSH folder. The path is checked as written before the disk is touched, so `\\server\share` is never contacted, and again after links are followed. For a file from anywhere else, and for text: nowhere. Limits: 16 levels, 256 files, 4 MiB a file, 16 MiB in all, 100 000 settings and blocks, 4096 names in a listed folder and 65 536 names for all wildcards. A limit that is hit is an error in the diagnostics.
- **Unknown and unused directives are kept** in the host's `extra` and written back on export. Those that run a program are kept apart, as inactive text, and exported only as comments. A private key pasted into any setting is never kept. Sharing hosts strips the key files, inactive text and source paths.
- **`ProxyCommand` is the exception**, because Shellglow has a field for it. The import preview names every such command first, never cut short, before the host is added; accepting the import is the authorisation. `ssh_config.local_commands = off` refuses it whenever a host connects, whatever the host came from.
- **Live source.** Off by default. A reading OpenSSH would refuse is never used: the last valid one stays, or none at first. So is one whose hosts would take too long to look up. Changes are found by polling sizes, times and folder listings, and read once they settle. Shellglow writes to no configuration and never removes a saved host: a host that left the configuration is reported as orphaned.
- **Policy only tightens.** Three new keys: `ssh_config.local_source`, `ssh_config.local_commands` and `ssh.system_client` (ADR 0046). Locked `ssh.*` and `forwarding.*` values are marked on the resolved configuration.

## Consequences

- Imports change: a second `SetEnv` line no longer adds to the first, `Host` matching is case-sensitive, and `IdentitiesOnly yes` with a key turns the agent off for the host. Each is what `ssh` does, apart from the last: `ssh` would still ask the agent for that one key.
- Canonicalisation through DNS isn't done, so configurations that rely on it resolve with the name as written.
- Polling notices a change a little late, and does a small amount of work while a source is watched.

## Alternatives

- **Running `ssh -G`** gives exact answers, but it runs `Match exec`, needs OpenSSH installed and gives no origins. It is used only in tests, on fixtures without `exec`.
- **A crate for the parser or for file notifications** would be a new dependency; none gives origins with bounded includes, and notifications differ by platform and miss network homes.
- **Confirming `ProxyCommand` at every connection** would need a new question in the session layer and the window. The maintainer decided that confirming once, at import, is enough.
