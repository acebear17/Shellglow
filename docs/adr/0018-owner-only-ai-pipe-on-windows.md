# ADR 0018 — The AI pipe on Windows lets in only its own account

- **Status:** Accepted
- **Date:** 2026-12-05
- **Amended:** 2026-12-06 by [ADR 0021](0021-amendments-to-the-founding-adrs.md) R9: the unsafe wrapper moves from `shellglow-mcp` to `shellglow-osbind`, the only crate with unsafe code. Behaviour unchanged.

## Decision
1. **An access list of one.** On Windows the AI access endpoint is a named pipe. Each pipe instance is made with an access list that gives this account (the user the running Shellglow belongs to) all access and nobody else any: `D:P(A;;GA;;;<this account's SID>)`, protected so nothing is inherited. Remote clients stay refused as before, and whoever connects still has to show this run's token.
2. **`windows-sys` for it, at the version already in the build.** The Windows calls that read this account's id and turn the list into a security descriptor come from `windows-sys` 0.61.2, the version tokio, mio and socket2 already bring, with the features `Win32_Foundation`, `Win32_Security`, `Win32_Security_Authorization` and `Win32_System_Threading`. It is a Windows-only dependency of `shellglow-mcp`. No new crate enters the build.
3. **A small, unsafe wrapper.** The calls have no safe form, so `shellglow-mcp/src/owner_only.rs` holds them, each `unsafe` block with the reason it is sound, and nothing else in Shellglow is `unsafe`. The core keeps `forbid(unsafe_code)`. The account id is checked to be only `S`, digits and dashes before it goes into the list.

## Why
Without a list of its own, Windows gives a new pipe the default one: full control to the system, administrators and the owner, and reading to everyone. The token already kept other accounts on a shared computer from being served, but they could still reach the pipe, connect and use up the places kept for connections that haven't shown who they are yet. With one entry, Windows turns them away before Shellglow sees them.

## Other options
- **The `windows` crate** (the higher-level bindings): a larger dependency for the same few calls.
- **Leave the default list and rely on the token:** safe for what it protects, but leaves other accounts a way to take the waiting places, so it was recorded as an open question and is now closed.
- **The `OW` (owner rights) alias in place of the SID:** the owner of a new object can be the Administrators group for an elevated run, which would let other administrators in.
