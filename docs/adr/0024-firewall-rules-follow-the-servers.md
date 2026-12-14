<!-- SPDX-License-Identifier: GPL-3.0-only -->
# ADR 0024 — Firewall rules follow the servers

- **Status:** Accepted (2026-12-07); amended after review (findings 2, 3, 5), and on 2026-12-12 (who owns what is
  open: see "Ownership")
- **Date:** 2026-12-07
- **Relates to:** ADR 0004 (#1 budgets), ADR 0021 R9 (`unsafe` only in shellglow-osbind), AGENTS.md "Threading", "UI"

## Context
The maintainer turned on "Let other computers connect" on the Local servers page and Windows never showed its own
question ("Windows Defender Firewall has blocked some features of this app… Allow access"). They asked whether
an inbound allow rule isn't needed, on Windows and on Linux's firewalls.

Why no question appeared: Windows asks only when a program first **listens on an address other computers can
reach** and no rule names that program. The switch only changes a setting. Servers already running keep
listening on 127.0.0.1 until they are started again, and nothing listens for other computers until a server is
started after the switch is on. On the maintainer's computer no rule names any Shellglow program (read on 2026-12-07,
without changing anything), so no earlier "allow" explains it: no server had listened for other computers yet.
Had one done so, Windows would have asked, and an "Allow" there makes rules for **every port** of the program,
for good. Shellglow's own "Allow in Windows Firewall" button did the same.

So a rule is needed (Windows lets in nothing that no rule allows, firewalld and ufw likewise), and the rules that
existed were wider and longer-lived than any server.

## Options
1. **Keep one rule for the whole program** (Windows' own question, or Shellglow's button). One question ever;
   every port of the program open for good, servers running or not. Refused by the maintainer.
2. **One rule per running server's port, opened when it starts and closed when it stops.** A question for an
   administrator's yes at each start and stop.
3. **A helper with administrator rights** (a Windows service or a polkit-allowed program) that opens and closes
   ports without asking. No questions, but a new privileged component installed with the app, and anything that
   could talk to it could open ports. Not now.
4. **Open a server's port on start, close everything only at quit.** Half the questions of option 2, but a
   stopped server's port stays open until Shellglow quits, which is what the maintainer asked to avoid.

## Decision
Option 2, with the questions batched where one change can carry several rules.

- **What is let in.** For each server that listens for other computers: its own port and protocol, and nothing
  else (HTTP, FTP, SSH, Telnet and the speed test over TCP; TFTP, DNS, DHCP, NTP and Syslog over UDP; the scheduler
  listens nowhere). FTP sends files on ports of their own, so when other computers may connect it takes them from a
  fixed range, **TCP 50100–50199** (`FTP_PASSIVE`), which is let in with it. TFTP answers from a port the system
  picks, but it speaks first, so the firewall's state tracking lets the replies in on every system here.
- **When.** Opened as the server starts; closed when it stops (from the page, by its own timer, or by turning the
  server off), when "Let other computers connect" is turned off (which now also stops the servers listening for
  other computers: they would otherwise stay reachable where no firewall is on; they stop first and the rules go
  after, so nothing listens once the Public networks' rule is gone), and when Shellglow quits. What closes when is
  decided by one model (amended 2026-12-12, replacing "a close takes away only what was asked for before it was
  requested"):
- **Ownership.**
  - *A rule is a port.* What is counted is the thing in the firewall: a protocol and its ports, whatever server
    it was made for. A server that starts on exactly the ports another server's rule is for shares that rule
    (nothing is asked), under the name it was made with. A port inside another rule's range (FTP's 50100-50199,
    say) is a rule of its own.
  - *A start owns a lease.* Each start gets a lease on the rules it needs. A rule goes only when its last lease is
    given back, and a lease is given back only by whoever started the server, once it no longer listens: a start
    that can't listen gives back its own and nothing else; a server stopped on its own, or one that has started
    and isn't in the list yet, keeps its rules, and the Public networks' rule, until it has stopped. The Public
    networks' rule goes with the last port rule.
  - *A start belongs to a stretch of time*, taken when it is asked for. Turning "Let other computers connect" off
    ends that stretch: the servers in the list stop and their leases are given back with one question; every
    start asked for before is turned away wherever it has got to (it gets no lease; one it has is no longer
    honoured, so its server stops and gives it back), also when the switch is on again by then. A start asked for
    after the switch is on again is a new one, and keeps what it opens. The setting is still read again once the
    server listens and once the firewall has answered.
  - *Quit ends everything.* From Quit on no start gets a lease; one whose question is being answered is waited
    for; then every rule goes, whoever has a lease on it.
  - *Written down before, struck out after.* What may be in the firewall is in the ledger before the firewall is
    asked and leaves it only once it is known gone: a Windows change that ran and failed part-way (its rules and
    the Public networks' one may be there), a close answered No, and what an earlier run left and this one
    couldn't close, all stay written down, also once this run writes the ledger for itself. On Windows they go
    with this run's next close, in the same question; elsewhere at the next start. Two exceptions: firewalld's
    ports from before a restart of Linux are forgotten, since the restart closed them; and what is left in one
    Linux firewall is forgotten when this run opens a port in another one (the person changed firewalls), since
    the ledger is for one firewall.
  - Where this is in the code (2026-12-14; the rules above are unchanged): `Servers` in `shellglow-core` has the
    list of running servers. Whoever takes a server off it stops it and then gives its lease back, and only core
    can give or take leases. The window asks for a server to start or stop and shows what happens (ADR 0001 #5).
- **Windows Firewall.** One rule per port, for this program only (`-Program`), Private and Domain profiles,
  group `Shellglow servers`, named `Shellglow servers: <server> <TCP|UDP> <port>`: fixed words and numbers, never
  anything typed. Public networks stay closed: while any server runs, a blocking rule for this program on the
  Public profile (`Shellglow servers: Public networks`, same group) keeps Windows' own question from appearing on
  a computer that is on a Public network as well as a Private one (its "Allow" there would open every port); it is made when
  missing, stays as it is when another server starts, and goes
  with the last server. Its name alone doesn't make it that rule (amended 2026-12-12): it counts as there only
  when it blocks everything of the program on Public networks (every protocol, port, address, network card,
  Windows service, user and kind of connection); beside one that was narrowed, a whole one is made, and the narrowed one is never taken away first.
  Everything the administrator's script needs to know is read before it changes anything, so a reading that
  fails leaves nothing half-made. On Public-only networks the page says to make the network Private. Blocking rules for this program on Private and Domain networks (Windows makes them when its own
  question is answered "Cancel") would win over Shellglow's, so they go when a server opens, as the old button
  did; one that also covered Public is replaced by a Public-only one. Only the rules that would win go (a protocol
  and port being opened, from any address), and one that also covered Public is narrowed to Public, never swapped
  for a rule that blocks more. A blocking rule that also names ports no server asked for is the person's own
  (amended 2026-12-12; it used to go like the others, which let in what it kept out of those other ports): it
  stays whole, and the server is reported as blocked by a rule the person already has. A rule for every port is one
  of those too, unless Windows' own question made it (amended 2026-12-12): Windows names those
  `TCP Query User{…}` or `UDP Query User{…}` in every language, and only they go. The program's path still never becomes
  script text (base64 in the administrator's script, an environment variable in the check). On Windows the rule is
  made **before** the server listens, so Windows' own question (which would make a rule for every port) never
  appears; if the server then can't listen, the rule is closed again.
- **Linux.** The firewall in charge is found without an administrator: firewalld (`firewall-cmd --state` says
  `running`), else ufw (installed and `ENABLED=yes` in `/etc/ufw/ufw.conf`), else nftables (`systemctl is-active
  nftables`, and the ruleset it loads, `/etc/nftables.conf` or, on Fedora and RHEL, `/etc/sysconfig/nftables.conf`,
  has a `table inet filter` whose input chain has `policy drop`; a ruleset that is there but can't be read makes
  it a firewall Shellglow can't change). Changes go
  through `pkexec` with the tool's full path and its arguments as a list, or `/bin/sh` given a fixed script of
  Shellglow's own with everything else as its arguments (nftables' reset, ufw's changes); with `LC_ALL=C`, so
  what the tool says can be read.
  - firewalld: `firewall-cmd --add-port=<port>/<proto> …` in the default zone, **run time only** (no
    `--permanent`): a restart never leaves it open. All of a change's ports go in one command. A port firewalld
    reports `ALREADY_ENABLED` was the person's own: it is left open and never removed.
  - ufw: `ufw allow proto <p> from any to any port <port> comment shellglow-server`, deleted with `ufw delete`
    and exactly the same rule. `ufw status` is read first, in the same question: a rule the person has for that
    port and protocol from any address, whatever it does (allow, deny, reject, limit), is left alone and nothing
    is added, because ufw would take Shellglow's as the same rule and rewrite theirs (`Rule updated`) with
    Shellglow's comment, and a later clean-up would delete it. What that rule does is read too (amended after the
    fifth audit): ALLOW and LIMIT let others in, so the server counts as reachable (held, never Shellglow's to
    delete); DENY and REJECT keep them out, so the server is reported as **blocked by a rule the person already
    has** (`Reach::Blocked`, shown on the page as such), and the rule is still left as it is. While `ufw status`
    says `Status: inactive` nothing keeps other computers out, and nothing is added. Only a rule ufw reports
    `Rule added` is Shellglow's; one it skipped or updated was there already and is never written down as open or
    pending, nor deleted (its earlier comment can't be known, so it isn't put back). ufw takes one rule per
    command, so (amended after the fifth audit) the list and every rule of a change go in **one** administrator
    question: a fixed `/bin/sh` script (`UFW_OPEN`; `UFW_CLEAN` for deletes and the clean-up) with ufw's path,
    the protocols, ports and address halves as its arguments (`$1`…), never part of its text, and checked again
    there (`tcp|udp`, digits and `:`, `any|0.0.0.0/0|::/0`). It reads the list as Shellglow does (tested against
    Rust's reading in a real shell) and says what it found and added in marked sections. ufw
    adds an IPv4 and an IPv6 half and reports each (`Rule added`, `Rule added (v6)`): each half is Shellglow's
    on its own, written down as such, and a half that alone was added is deleted alone (`from 0.0.0.0/0` or
    `from ::/0`), never the person's other half.
  - nftables: a chain of Shellglow's own, `inet filter shellglow_servers`, jumped to from the top of the input
    chain, written whole in one `nft -f -` transaction each time (the handle of the jump comes back with `-e -a`).
    Closing the last port flushes the chain and deletes the jump and the chain in one transaction: when the chain
    is gone (the ruleset was loaded again), the transaction fails as a whole, so a handle that now names someone
    else's rule is never deleted. Run time only. When the jump's handle isn't known, or a transaction fails,
    Shellglow starts afresh in the same administrator question: one fixed `/bin/sh` script (Shellglow's own
    text, with the `nft` path as its argument) lists the input chain with handles, deletes every rule that jumps
    to `shellglow_servers` by its handle, deletes that chain, and, when opening, writes it again. A failure is
    never taken as "nothing open" on nftables: the openings stay written down until the chain is known gone.
  - No firewall on (or nftables whose input accepts everything): nothing is asked; the page says other computers
    can reach the servers without any change.
  - A firewall Shellglow can't change safely (iptables or netfilter-persistent services, whose rules only the
    administrator can read; nftables rules of the person's own shape): nothing is touched; the page names the
    ports to let in.
- **Leftovers.** What Shellglow opened is written to `firewall-openings.txt` in the profile (the firewall, the
  Linux start's boot id, the nftables jump handle, each port, and on Windows that the Public networks' rule may be there), before the change on Windows, nftables and
  ufw (each ufw rule written as `pending` before ufw is asked, and written again as `open` once ufw said it
  added it, so a rule that was the person's own leaves the list) and after it on firewalld. At the next
  start, if the file is there: on Windows every rule of the group for this program goes (nothing is open yet in
  that run); on ufw, in one question, each `open` rule is deleted (one already gone is fine), and a `pending` one
  only when `ufw status` lists it with Shellglow's comment (as that half, IPv4 or IPv6; a list ufw can't give
  leaves it alone). An inactive ufw lists no rules, so a `pending` rule can't be told from the person's own: it stays
  written down for a later start where ufw is active (`ufw show added` would list it, but in a form that doesn't
  say which half, so it isn't relied on; while ufw is inactive the rule lets nothing in); on firewalld only within the same start of Linux (otherwise its run-time rules are gone already); on
  nftables nothing is asked when `nft` isn't there; within the same start the chain goes by the jump's handle;
  after a restart only a saved ruleset can have kept it, so `/etc/nftables.conf`, `/etc/sysconfig/nftables.conf`
  and the files they include by a plain absolute path are read (without an administrator) for `shellglow_servers`,
  each opened as a regular file of at most 1 MiB (looked at before it is opened, so a named pipe is never opened
  and waited on; text that isn't UTF-8 counts as can't be read), and only when the chain is named there (or a file is there but
  can't be read, isn't a regular file or is larger, or an include can't be followed: a pattern, a relative path, a
  nested include) is every jump to it
  found and taken away; otherwise the list is dropped without a question. Start-up checks only whether the file
  exists: no program is run unless it is there (ADR 0004 #1).
- **The old rule for every port.** The page reads, without an administrator, whether a rule outside the group
  lets other computers reach every port of this program (Shellglow's old `Shellglow` rule, or one Windows made
  from its own question), and offers "Remove it".
- **Questions for an administrator's yes (the trade-off).** One when a server starts, one when it stops, one for
  all of them when "Let other computers connect" is turned off (a server still starting then, or being stopped on
  its own, closes with a question of its own once it has stopped), one at quit if anything is open, and one at the
  next start after a crash. On ufw too, reading its list and every rule of the change are that one question
  (amended after the fifth audit; FTP's two rules used to be three questions). A No when opening means the server doesn't
  start (on Windows its own question would otherwise appear, and its "Allow" opens every port); a No when closing
  keeps the port known and written down, and Shellglow tries again at quit and at the next start. Fewer questions
  would need option 3 or 4.
- **Threading.** Every change runs on a blocking thread and may wait for the person's answer; the window's thread
  reads only what is open (`Keeper::is_open`, `known_system`), which never waits. Everything that runs goes
  through a `Runner`, so tests never change the computer's firewall.

## Consequences
- The firewall is open only for running servers, only on their ports, and only for this program on Windows.
- More questions for an administrator's yes than before (see the trade-off above).
- FTP's passive ports are a fixed range when other computers may connect; on this computer alone they are still
  any port.
- On Linux a polkit agent must be running to ask; without one pkexec refuses and the page says so plainly.
- After a crash while ufw was being asked, the next start reads `ufw status` (it needs an administrator) in the
  same question that deletes the rules. After a restart, nftables asks nothing unless the saved ruleset
  names Shellglow's chain.
- Not covered: a computer whose Windows Firewall is turned off still gets the rules (harmless); a third-party
  firewall on Windows; firewalld interfaces bound to a zone other than the default one; IPv6 for nftables beyond
  what `inet` gives.
