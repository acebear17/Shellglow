<!-- SPDX-License-Identifier: GPL-3.0-only -->
# ADR 0030 — Kinds of network scan: ping, fast, regular and intense

- **Status:** Accepted (2026-12-08)
- **Date:** 2026-12-08
- **Relates to:** ADR 0004 (policy, performance budgets), AGENTS.md "UI", "Threading"

## Context
The **Network scan** tool only found which hosts were up, by knocking on ten common TCP ports and reading the
neighbour (ARP) table. The maintainer asked for a choice next to the target: a ping scan, a fast scan, a regular
scan and an intense scan that covers every TCP port and UDP too, with a warning that the intense one is slow.
Well-known scanners have profiles with these names; their behaviour is the reference here, not their code or
data. Shellglow has no raw sockets (no SYN scan, no ICMP of its own, no OS fingerprinting by packet shape) and
must stay GPL-3.0-only with no new dependency.

## Decision
- **Four kinds, in this order:** Ping, Fast, Regular (the first chosen), Intense (`tools::scanprofile::Profile`).
  The front end passes the kind as the tool's second input; nothing means Regular. The choice is kept for the
  session like the tool page's other choices; it is not a new setting, so there is no policy key.
- **Finding hosts, every kind:** at the same time as knocking on the ten discovery ports (a refusal proves the
  host is up), Shellglow runs the system's own `ping` once per address (`ping -n 1 -w 1000 -4` on Windows,
  `ping -c 1 -W 1 -n` on Linux, at most 64 at once, 5 s each at most). Only a reply line with a time-to-live
  counts: Windows prints "Destination host unreachable" with success when a router answers. A missing or
  refused `ping` is silence, never an error. The ARP table is read as before.
- **Ping:** finds hosts only. No port scan; the report lists only who is up.
- **Fast:** the 100 ports of `topports::FAST`, 500 ms per port, 512 connections at once.
- **Regular:** 1000 ports (`topports::regular()`: FAST, then 218 registered ports, then IANA system ports
  from 1 upward until there are 1000), 1000 ms per port, 128 at once.
- **Intense:** all 65,535 TCP ports at 500 ms and 512 at once; then a UDP pass; then service detection by
  reading what each open port says first (for plain web ports, the answer to `HEAD /`), 2 s per port, 32 at once;
  then a guess at the system from the ping reply's time-to-live (≤64 Unix-like, ≤128 Windows, else network
  device) or, without one, from Windows-only ports (135, 3389, 5985). The guess is labelled as a hint.
- **UDP, honestly bounded:** 13 ports, each with a question its service answers: DNS 53, rpcbind 111, NTP 123,
  NetBIOS 137, SNMP 161 (v1 `public`, sysDescr), IPMI 623, SQL Server browser 1434, SSDP 1900, STUN 3478,
  SIP 5060, NAT-PMP 5351, mDNS 5353, CoAP 5683. Each is asked twice, waiting 1 s. An answer is **open**; an ICMP
  "port unreachable" (refused on Linux, reset on Windows) is **closed**; silence is **open|filtered**. Other
  errors mean this computer could not ask and are counted as not tried. A full 65,535-port UDP sweep is not
  offered: without raw sockets silence can't be told from a closed or filtered port, so it would take hours to
  say nothing.
- **Port lists:** written for Shellglow from the IANA registry and common practice. Nmap's `nmap-services`
  frequency data is under the Nmap Public Source License and is not copied or derived from.
- **Bounded and cancellable:** all work goes through `in_parallel`, which checks the Stop button between every
  probe. TCP connections never exceed 512 at once over all hosts, UDP 64, banners 32. Progress (stage, done,
  total) goes to the UI about 500 times per stage at most and is shown at most every 150 ms.
- **Policy:** `tools.network_scanner` still turns the whole tool off, whatever the kind.

## Consequences
- An intense scan of one quiet host can take about a minute; of a busy /24, much longer. The UI warns before.
- Connect scans are visible in the scanned hosts' logs; the help says to scan only what you may.
- The banner text and system guess come from the scanned host and are shown as they are, as plain characters.
