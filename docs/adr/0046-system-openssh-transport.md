<!-- SPDX-License-Identifier: GPL-3.0-only -->
# ADR 0046 — An optional transport through the system's OpenSSH client

- **Status:** Accepted (2026-12-12)
- **Date:** 2026-12-11
- **Relates to:** ADR 0004 (policy), ADR 0045, ROADMAP "What only the system's `ssh` can do"

## Context

Some configurations need what the native engine lacks: GSSAPI, PKCS#11, security keys, `BindInterface`, `Tunnel`. The computer's own `ssh` has them. It also has its own rules, so using it must not become a way round Shellglow's policy or its handling of secrets.

## Decision

The long-term way is to add each missing feature to the native engine (ROADMAP, "Later"). The system client is an optional stopgap until then, and a feature that becomes native no longer needs it.

The native engine stays the default and is unchanged. The system client is a second transport a person chooses for a host, and only where `ssh.system_client` allows it (off by default). Shellglow never switches between the two by itself, not even after a failure.

`openssh::system` is an isolated adapter that finds the program and plans the connection. It starts no session. Starting and stopping the process is the session layer's work and isn't part of this change.

| Topic | Native engine | System client |
|---|---|---|
| Runs | In Shellglow | As a process in a pseudo-terminal |
| Available | Everywhere | Where `ssh` is installed. On Windows the one in `System32\OpenSSH` is tried first, then absolute folders of `PATH` |
| Secrets | From the vault or a password manager | None from Shellglow. `ssh` asks on its terminal, or uses the agent |
| Host keys | Shellglow's list | `known_hosts` |
| Files, monitoring, forwards panel | Yes | No: there is only a terminal |
| Cancel | Closes the connection | Ends the process and those it started |

- **What the client reads.** One file written for the connection, passed with `-F`, so neither `~/.ssh/config` nor the system-wide file is read and `Match exec` can't run. It is removed afterwards and holds no secret Shellglow keeps; what the person wrote in their own configuration, such as a token in `SetEnv`, is copied, so the file is as private as that configuration. On Unix only its user can read it; on Windows it takes the rights of its folder, so the caller gives a private one.
- **Policy.** Passed as `-o` and written at the top of the file. Both are needed: for a jump host `ssh` starts itself again with the file but without the `-o` options. Each host on the way has a block of its own, and a plan with an unresolved jump host is refused.
- **Algorithms.** Where policy locks a list or forbids older algorithms, the client gets the overlap of policy's list and the host's, and older algorithms only where the host names them. If nothing is left, the connection is refused, because an empty list would mean the client's own.
- **Ways round policy that are closed.** Shared connections (`ControlMaster`) and background clients are never passed on. With forwarding restricted, the `~C` command line is off; with it forbidden, `Tunnel` is too. With host key checking decided by policy, the exceptions for localhost and DNS are off.
- **Directives that run programs** are passed only once a person confirmed them and `ssh_config.local_commands` permits it. Otherwise `LocalCommand` and `KnownHostsCommand` are left out, and a host that needs a `ProxyCommand` is refused.
- **Arguments.** The host name comes after `--` and may hold only characters of a name. No field of a plan can carry a secret.

## Consequences

- Passwords saved in Shellglow can't be used with this transport. Feeding them through `SSH_ASKPASS` would hand them to another program and needs its own decision.
- The client trusts its own `known_hosts`, so a server can be known to one transport and new to the other.
- An older client may refuse an option it doesn't know. It then fails to start rather than connecting with less.
- `ssh.post_quantum` isn't passed on: it is a preference, and the client has its own.
- Before a session uses this, the session layer needs process-tree cancellation on Windows and Linux, and tests with a real server.

## Alternatives

- **Only adding the missing features to the native engine** is the long-term way above. It needs platform code for each, so it can't serve people who need one of them soon.
- **Passing the person's own file and only adding `-o`** is simpler, but runs `Match exec` and leaves jump hosts outside policy.
- **Falling back when the native engine fails** would change who checks the server's key without the person noticing.
