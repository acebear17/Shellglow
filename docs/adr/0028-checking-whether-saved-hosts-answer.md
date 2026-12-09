<!-- SPDX-License-Identifier: GPL-3.0-only -->
# ADR 0028 — Checking whether saved hosts answer

- **Status:** Accepted (2026-12-08)
- **Date:** 2026-12-08
- **Relates to:** ADR 0004 (#1 budgets: ~0% idle CPU, startup never waits on the network), ADR 0007 (R4 screen readers, R5 every word translatable), AGENTS.md "Threading", "Policy", "Performance"

## Context
The Hosts page said nothing about whether a host could be reached until a connection to it failed. The maintainer
asked for offline hosts to be greyed out, for a way to hide them, and for the state to be reliable: several
signals, and no flapping. This is the first time Shellglow contacts the person's hosts without being asked to
connect, so it is new background network activity and needs a decision.

## Decision
- **What a check is.** One TCP connection to the port a session would use (the host's own, or its group's, or
  the protocol's usual one), closed as soon as it opens. Nothing is sent and nobody signs in. The name is looked
  up first; each address (at most four) is tried within one 5-second budget. No ICMP: raw sockets need
  privileges, and a host that answers pings may still refuse the service.
- **Several signals, told apart** (`shellglow_core::online::Found`): *answered*; *refused* (the host turned the
  connection away: nothing listens); *silent* (no answer in time); *no name* (the name server says the name
  doesn't exist); *no route* (the host unreachable); and *unsure* (this computer has no network or no way out
  of it, i.e. network unreachable, a name server that didn't answer, no ports left...). Unsure says nothing about the host and changes nothing.
  A session that becomes ready is an answer; one that fails to connect or drops triggers a check at once.
- **Settling (hysteresis).** Unknown until first checked. Online after **one** answer. Offline only after
  **3** failed checks in a row spanning at least **60 s**. A failure that isn't settled yet shows as doubt in
  the tip ("Not answering ... checked again before it is called offline"), not as offline. The state machine
  (`online::Board`) is pure; its time is the injected clock's monotonic time.
- **When.** Hosts that answer: every **120 s**. A failure is confirmed after **30 s**. Offline hosts: after
  **60 s**, doubling to at most **10 minutes**. Checks start from the engine's 20-second tick and once at
  start-up (started, never waited for), at most **16** per tick and **4** at once, so even a long managed host
  directory stays light: a handful of TCP handshakes a minute, no work on the UI thread beyond reading the list.
- **What is never checked.** Serial ports, local shells, WSL, files and web pages, S3, XDMCP (not TCP), hosts
  reached through a jump host or a proxy (checking them would mean signing in to the jump host or using the
  proxy's credentials), hidden imported hosts, and protocols policy turned off. Nothing is checked while
  Shellglow is locked, and a check that ends after locking is let go unheard.
- **This computer (amended 2026-12-08).** Local shells and WSL systems aren't checked over the network, but they
  take part in the same states: one whose program (or WSL system) is found is **online**, lit like an online
  host, and one that isn't is **offline**, greyed with "Not found on this computer" (`online::local_reach`, from
  what was last looked for: the PATH and the WSL list are read off the window's thread once a minute, and a
  program not looked for yet is unknown until it is; it doesn't wait for checks to be on). The "This computer" cards are found shells, so
  they are always online. Serial ports stay unknown.
- **Name lookups.** A lookup runs on a thread of its own and can't be stopped, so one that outlasts the budget
  keeps running. A name is never looked up again while its earlier lookup is still running, and at most **8**
  run at once (`online::LOOKUPS`); a check that finds no room is *unsure*. An IP address needs no lookup.
- **Setting and policy.** `hosts.check_reachability` (bool, **default on**, shown under Settings › Hosts; policy
  can turn it off, which also clears what was known). On by default because it only touches hosts the person
  saved and connects to anyway, costs a few handshakes a minute, and is what the maintainer asked for.
  `hosts.hide_offline` (bool, default off, not shown in Settings) keeps the Hosts page's "Hide offline" choice.
  Its neighbour `hosts.hide_grouped` (bool, default off, not shown in Settings) keeps "Hide
  grouped": with it on, a search or tag filter lists only the hosts directly in the group being shown, so hosts
  in groups stay in their groups. A host is put in a group by carrying its card onto the group's card (or onto a
  crumb above, the top one taking it out of every group), with the target highlighted and Esc giving up; the
  host editor's Group choice does the same from the keyboard. Managed hosts and groups refuse the move.
- **The window.** An offline host's icon takes `Theme.faint`; the icon's tip and the card's screen-reader
  description say the last result and time. The host card's dot now comes from the same session states and the
  same colour function (`Dot.tone`) as its tab's dot,, so a session that failed shows red on both.

## Consequences
- Hosts' addresses see a TCP handshake from Shellglow every few minutes. Some intrusion-detection systems may
  log them; the setting (or policy) turns them off.
- A host that answers its port but refuses sign-ins shows online: the check is about reachability, not access.
- Hosts behind jump hosts or proxies show as unknown.
